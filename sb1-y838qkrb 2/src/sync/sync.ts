// Push/pull sync with tm-server, by revision (crates/tm-server/README.md, "Sync").
//
// The phone is the source of truth. Each record carries a revision the phone raises on
// every change; the server keeps the highest. One round:
//   1. pull everything changed since our cursor; a newer server copy replaces ours,
//      a server delete removes ours;
//   2. push every record whose revision the server hasn't confirmed; a delete here is
//      pushed as DELETE.
// On a revision clash (another device wrote the same or a later revision between our
// pull and push) the phone's copy is raised past the server's and sent again once:
// the last device to edit wins.

import type { Session, View } from '../engine/types';
import { db, kvGet, kvSet, type StoredContact, type StoredSession } from '../storage/db';
import { HttpError, type ServerClient } from './api';

const SESSIONS_CURSOR = 'sync_cursor_sessions';
const CONTACTS_CURSOR = 'sync_cursor_contacts';
const PAGE = 200;

export interface SyncReport {
  pulled: number;
  pushed: number;
  /** Records removed here because another device had deleted them. */
  deletedHere: number;
}

interface ListPage<T> {
  items: T[];
  cursor: string;
  has_more: boolean;
}

interface RemoteSession {
  id: string;
  revision: number;
  deleted: boolean;
  updated_at: string;
  session?: Session | null;
  view?: View | null;
  location?: StoredSession['location'] | null;
}

interface RemoteContact {
  id: string;
  revision: number;
  deleted: boolean;
  updated_at: string;
  name?: string;
  phone?: string;
  relationship?: string | null;
}

async function pullAll<T>(client: ServerClient, path: string, cursorKey: string, apply: (item: T) => Promise<boolean>): Promise<number> {
  let cursor = (await kvGet<string>(cursorKey)) ?? '0';
  let changed = 0;
  for (;;) {
    const { status, body } = await client.authed('GET', `${path}?since=${encodeURIComponent(cursor)}&limit=${PAGE}`);
    if (status !== 200) throw new HttpError(status, body);
    const page = body as unknown as ListPage<T>;
    for (const item of page.items) if (await apply(item)) changed++;
    cursor = page.cursor;
    await kvSet(cursorKey, cursor);
    if (!page.has_more) return changed;
  }
}

async function applyRemoteSession(r: RemoteSession): Promise<boolean> {
  const d = await db();
  const tx = d.transaction('sessions', 'readwrite');
  const cur = await tx.store.get(r.id);
  let changed = false;
  if (r.deleted) {
    if (cur) {
      await tx.store.delete(r.id);
      changed = true;
    }
  } else if ((!cur || r.revision > cur.revision) && r.session && r.view) {
    const updated = Date.parse(r.updated_at) || Date.now();
    await tx.store.put({
      id: r.id,
      created_at: cur?.created_at ?? updated,
      updated_at: updated,
      revision: r.revision,
      synced_revision: r.revision,
      session: r.session,
      view: r.view,
      ...(r.location ? { location: r.location } : {}),
    });
    changed = true;
  }
  await tx.done;
  return changed;
}

async function applyRemoteContact(r: RemoteContact): Promise<boolean> {
  const d = await db();
  const tx = d.transaction('contacts', 'readwrite');
  const cur = await tx.store.get(r.id);
  let changed = false;
  if (r.deleted) {
    if (cur) {
      await tx.store.delete(r.id);
      changed = true;
    }
  } else if ((!cur || r.revision > cur.revision) && r.name && r.phone) {
    await tx.store.put({
      id: r.id,
      name: r.name,
      phone: r.phone,
      ...(r.relationship ? { relationship: r.relationship } : {}),
      revision: r.revision,
      synced_revision: r.revision,
      updated_at: Date.parse(r.updated_at) || Date.now(),
    });
    changed = true;
  }
  await tx.done;
  return changed;
}

type Store = 'sessions' | 'contacts';

async function markSynced(store: Store, id: string, revision: number): Promise<void> {
  const d = await db();
  const tx = d.transaction(store, 'readwrite');
  const cur = await tx.store.get(id);
  if (cur) {
    if (cur.deleted && cur.revision <= revision) {
      await tx.store.delete(id); // the server has the delete; the tombstone can go
    } else {
      await tx.store.put({ ...cur, synced_revision: Math.max(cur.synced_revision, revision) } as never);
    }
  }
  await tx.done;
}

async function removeLocal(store: Store, id: string): Promise<void> {
  await (await db()).delete(store, id);
}

/** Raise a local record's revision past the server's, so the next PUT is accepted. */
async function bumpPast(store: Store, id: string, serverRevision: number): Promise<number | undefined> {
  const d = await db();
  const tx = d.transaction(store, 'readwrite');
  const cur = await tx.store.get(id);
  let rev: number | undefined;
  if (cur) {
    rev = Math.max(cur.revision, serverRevision) + 1;
    await tx.store.put({ ...cur, revision: rev } as never);
  }
  await tx.done;
  return rev;
}

function sessionBody(s: StoredSession) {
  return {
    revision: s.revision,
    session: s.session,
    view: s.view,
    ...(s.location ? { location: s.location } : {}),
  };
}

function contactBody(c: StoredContact) {
  return {
    revision: c.revision,
    name: c.name,
    phone: c.phone,
    ...(c.relationship ? { relationship: c.relationship } : {}),
  };
}

async function pushOne<T extends { id: string; revision: number; deleted?: boolean }>(
  client: ServerClient,
  store: Store,
  path: string,
  rec: T,
  body: (r: T) => unknown,
): Promise<'pushed' | 'gone'> {
  if (rec.deleted) {
    const { status, body: b } = await client.authed('DELETE', `${path}/${rec.id}`);
    if (status >= 300 && status !== 404 && status !== 410) throw new HttpError(status, b);
    await removeLocal(store, rec.id);
    return 'pushed';
  }
  let current = rec;
  for (let attempt = 0; attempt < 2; attempt++) {
    const { status, body: b } = await client.authed('PUT', `${path}/${current.id}`, body(current));
    if (status >= 200 && status < 300) {
      await markSynced(store, current.id, current.revision);
      return 'pushed';
    }
    if (status === 410) {
      await removeLocal(store, current.id); // deleted on another device; delete wins
      return 'gone';
    }
    if (status === 409 && attempt === 0 && typeof b.server_revision === 'number') {
      const rev = await bumpPast(store, current.id, b.server_revision);
      if (rev === undefined) return 'gone';
      const fresh = await (await db()).get(store, current.id);
      if (!fresh) return 'gone';
      current = fresh as unknown as T;
      continue;
    }
    throw new HttpError(status, b);
  }
  throw new Error('sync: record kept clashing with the server');
}

export async function syncOnce(client: ServerClient): Promise<SyncReport> {
  const report: SyncReport = { pulled: 0, pushed: 0, deletedHere: 0 };

  report.pulled += await pullAll<RemoteSession>(client, '/v1/sessions', SESSIONS_CURSOR, applyRemoteSession);
  report.pulled += await pullAll<RemoteContact>(client, '/v1/contacts', CONTACTS_CURSOR, applyRemoteContact);

  const d = await db();
  for (const s of await d.getAll('sessions')) {
    if (s.revision > s.synced_revision) {
      const r = await pushOne(client, 'sessions', '/v1/sessions', s, sessionBody);
      if (r === 'pushed') report.pushed++;
      else report.deletedHere++;
    }
  }
  for (const c of await d.getAll('contacts')) {
    if (c.revision > c.synced_revision) {
      const r = await pushOne(client, 'contacts', '/v1/contacts', c, contactBody);
      if (r === 'pushed') report.pushed++;
      else report.deletedHere++;
    }
  }
  return report;
}

/** Forget sync position (after sign-out or switching account). */
export async function resetSyncState(): Promise<void> {
  await kvSet(SESSIONS_CURSOR, '0');
  await kvSet(CONTACTS_CURSOR, '0');
  const d = await db();
  for (const store of ['sessions', 'contacts'] as const) {
    const tx = d.transaction(store, 'readwrite');
    for (const rec of await tx.store.getAll()) {
      if (rec.deleted) await tx.store.delete(rec.id);
      else await tx.store.put({ ...rec, synced_revision: 0 } as never);
    }
    await tx.done;
  }
}
