import { beforeEach, describe, expect, it } from 'vitest';
import { freshDb, nodeFactory, PUBKEY, shippedPackBytes } from '../test/engine';
import { EngineClient } from '../engine/engine';
import type { EngineEvent, View } from '../engine/types';
import { db, kvGet } from '../storage/db';
import { allSessionRecords, createSession, deleteSession, getSession, saveStep } from '../storage/sessions';
import { addContact, listContacts } from '../storage/contacts';
import { ServerClient, SignedOutError } from './api';
import { resetSyncState, syncOnce } from './sync';

/** A tiny stand-in for tm-server's sync routes: last-writer-by-revision, deletes are final. */
class MockServer {
  records = new Map<string, { kind: string; id: string; revision: number; deleted: boolean; seq: number; data: Record<string, unknown> }>();
  seq = 0;
  validAccess = new Set<string>(['a1']);
  refreshTokens = new Set<string>(['r1']);
  calls: string[] = [];
  refreshCalls = 0;
  issued = 1;

  put(kind: string, id: string, data: Record<string, unknown>) {
    const rev = data.revision as number;
    const cur = this.records.get(`${kind}/${id}`);
    if (cur?.deleted) return { status: 410, body: { error: 'gone' } };
    if (cur && rev <= cur.revision) return { status: 409, body: { error: 'stale', server_revision: cur.revision } };
    this.records.set(`${kind}/${id}`, { kind, id, revision: rev, deleted: false, seq: ++this.seq, data });
    return { status: 200, body: { id, revision: rev } };
  }

  fetch: typeof fetch = async (input, init) => {
    const url = new URL(typeof input === 'string' ? input : (input as Request).url);
    const method = init?.method ?? 'GET';
    const body = init?.body ? (JSON.parse(init.body as string) as Record<string, unknown>) : undefined;
    this.calls.push(`${method} ${url.pathname}`);
    const json = (status: number, b: unknown) => new Response(JSON.stringify(b), { status, headers: { 'Content-Type': 'application/json' } });

    if (url.pathname === '/v1/auth/refresh') {
      this.refreshCalls++;
      const t = body?.refresh_token as string;
      if (!this.refreshTokens.has(t)) return json(401, { error: 'unauthorized' });
      this.refreshTokens.delete(t);
      const n = ++this.issued;
      this.validAccess.add(`a${n}`);
      this.refreshTokens.add(`r${n}`);
      return json(200, { account_id: 'acc', access_token: `a${n}`, access_expires_in: 900, refresh_token: `r${n}`, refresh_expires_in: 86400 });
    }
    const auth = (init?.headers as Record<string, string> | undefined)?.Authorization?.replace('Bearer ', '');
    if (!auth || !this.validAccess.has(auth)) return json(401, { error: 'unauthorized' });

    const m = /^\/v1\/(sessions|contacts)(?:\/([^/]+))?$/.exec(url.pathname);
    if (!m) return json(404, { error: 'not_found' });
    const [, kind, id] = m;
    if (!id && method === 'GET') {
      const since = Number(url.searchParams.get('since') ?? '0');
      const items = [...this.records.values()]
        .filter((r) => r.kind === kind && r.seq > since)
        .sort((a, b) => a.seq - b.seq)
        .map((r) => ({ id: r.id, revision: r.revision, deleted: r.deleted, updated_at: '2026-01-01T00:00:00Z', ...(r.deleted ? {} : r.data) }));
      return json(200, { items, cursor: String(this.seq), has_more: false });
    }
    if (id && method === 'PUT') {
      const r = this.put(kind, id, body!);
      return json(r.status, r.body);
    }
    if (id && method === 'DELETE') {
      const cur = this.records.get(`${kind}/${id}`);
      this.records.set(`${kind}/${id}`, { kind, id, revision: (cur?.revision ?? 0) + 1, deleted: true, seq: ++this.seq, data: {} });
      return new Response(null, { status: 204 });
    }
    return json(405, { error: 'method' });
  };
}

const engine = () => new EngineClient(nodeFactory()(shippedPackBytes(), PUBKEY));
const step = (v: View): EngineEvent => {
  const c = v.current!;
  return c.kind === 'question' ? { type: 'answer', node: c.node, value: c.answers[0].value } : { type: 'done', node: c.node };
};
const intake = { conscious: true, breathing: true, obvious_bleeding: false, age_band: 'adult' as const, tags: [], mechanism: null };

async function signedIn(server: MockServer) {
  const client = new ServerClient('https://sync.test', server.fetch);
  await client.storeTokens({ account_id: 'acc', access_token: 'a1', access_expires_in: 900, refresh_token: 'r1', refresh_expires_in: 86400 });
  return client;
}

describe('sync with tm-server', () => {
  beforeEach(freshDb);

  it('pushes new sessions and contacts, then has nothing left to push', async () => {
    const server = new MockServer();
    const client = await signedIn(server);
    const e = engine();
    const s = await createSession(e.start(intake), { lat: 1, lon: 2, accuracy_m: 3, at: 4 });
    await addContact({ name: 'Pat', phone: '555' });

    const report = await syncOnce(client);
    expect(report.pushed).toBe(2);
    const stored = server.records.get(`sessions/${s.id}`)!;
    expect(stored.revision).toBe(1);
    expect(stored.data).toMatchObject({ revision: 1, location: { lat: 1, lon: 2, accuracy_m: 3, at: 4 } });
    expect(Object.keys(stored.data).sort()).toEqual(['location', 'revision', 'session', 'view']);
    expect((await getSession(s.id))?.synced_revision).toBe(1);

    const again = await syncOnce(client);
    expect(again).toEqual({ pulled: 0, pushed: 0, deletedHere: 0 });
  });

  it('pulls a newer copy written by another phone', async () => {
    const server = new MockServer();
    const client = await signedIn(server);
    const e = engine();
    const s = await createSession(e.start(intake));
    await syncOnce(client);

    // Another phone moves the session on.
    const c = e.apply(s.session, step(s.view));
    server.put('sessions', s.id, { revision: 5, session: c.session, view: c.view });

    const report = await syncOnce(client);
    expect(report.pulled).toBe(1);
    const local = await getSession(s.id);
    expect(local?.revision).toBe(5);
    expect(local?.session.events.length).toBe(2);
    expect(await kvGet('sync_cursor_sessions')).toBe(String(server.seq));
  });

  it('on a revision clash raises past the server and wins', async () => {
    const server = new MockServer();
    const client = await signedIn(server);
    const e = engine();
    const s = await createSession(e.start(intake));
    // The server already has revision 3 that this phone has not pulled.
    server.put('sessions', s.id, { revision: 3, session: s.session, view: s.view });
    // Simulate the clash at push time: pull sees nothing because the cursor is already past it.
    await (await db()).put('kv', String(server.seq), 'sync_cursor_sessions');
    const next = e.apply(s.session, step(s.view));
    await saveStep(s.id, next);

    const report = await syncOnce(client);
    expect(report.pushed).toBe(1);
    expect(server.records.get(`sessions/${s.id}`)!.revision).toBe(4);
    expect((await getSession(s.id))?.revision).toBe(4);
    expect(server.calls.filter((c) => c.startsWith('PUT')).length).toBe(2);
  });

  it('a delete here is sent as DELETE; a delete elsewhere removes it here', async () => {
    const server = new MockServer();
    const client = await signedIn(server);
    const e = engine();
    const a = await createSession(e.start(intake));
    const b = await createSession(e.start(intake));
    await syncOnce(client);

    await deleteSession(a.id, true);
    // Another phone deletes b.
    server.records.set(`sessions/${b.id}`, { kind: 'sessions', id: b.id, revision: 9, deleted: true, seq: ++server.seq, data: {} });

    const report = await syncOnce(client);
    expect(report.pulled).toBe(1);
    expect(server.calls).toContain(`DELETE /v1/sessions/${a.id}`);
    expect(server.records.get(`sessions/${a.id}`)!.deleted).toBe(true);
    expect(await allSessionRecords()).toEqual([]);
  });

  it('a PUT to something deleted elsewhere (410) drops it here', async () => {
    const server = new MockServer();
    const client = await signedIn(server);
    const e = engine();
    const s = await createSession(e.start(intake));
    server.records.set(`sessions/${s.id}`, { kind: 'sessions', id: s.id, revision: 2, deleted: true, seq: 0, data: {} });
    const report = await syncOnce(client);
    expect(report.deletedHere).toBe(1);
    expect(await getSession(s.id)).toBeUndefined();
  });

  it('refreshes an expired access token once, even with calls in parallel', async () => {
    const server = new MockServer();
    const client = await signedIn(server);
    server.validAccess.clear(); // a1 expired
    await Promise.all([client.authed('GET', '/v1/sessions?since=0'), client.authed('GET', '/v1/contacts?since=0')]);
    expect(server.refreshCalls).toBe(1);
    expect(await kvGet('auth_refresh_token')).toBe('r2');
  });

  it('a refused refresh signs this phone out', async () => {
    const server = new MockServer();
    const client = await signedIn(server);
    server.validAccess.clear();
    server.refreshTokens.clear();
    await expect(syncOnce(client)).rejects.toBeInstanceOf(SignedOutError);
    expect(await client.hasRefreshToken()).toBe(false);
  });

  it('after sign-out everything is pushed again to the next account', async () => {
    const server = new MockServer();
    const client = await signedIn(server);
    await addContact({ name: 'Pat', phone: '555' });
    await syncOnce(client);
    await resetSyncState();
    const [c] = await listContacts();
    expect((await (await db()).get('contacts', c.id))?.synced_revision).toBe(0);
    expect(await kvGet('sync_cursor_contacts')).toBe('0');
  });
});
