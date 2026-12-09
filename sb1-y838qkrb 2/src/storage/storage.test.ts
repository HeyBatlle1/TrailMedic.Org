import { beforeEach, describe, expect, it } from 'vitest';
import { freshDb, nodeFactory, PUBKEY, shippedPackBytes } from '../test/engine';
import { EngineClient } from '../engine/engine';
import type { EngineEvent, View } from '../engine/types';
import { allSessionRecords, createSession, deleteSession, exportSessions, getSession, listSessions, onLocalChange, saveStep, setLocation } from './sessions';
import { addContact, deleteContact, listContacts, migrateLegacyContacts } from './contacts';
import { deleteLegacyAssessments, legacyAssessmentCount } from './legacy';
import { getSyncSettings, updateSyncSettings } from './settings';

const engine = () => new EngineClient(nodeFactory()(shippedPackBytes(), PUBKEY));
const intake = { conscious: true, breathing: true, obvious_bleeding: false, age_band: 'adult' as const, tags: [], mechanism: null };
const step = (v: View): EngineEvent => {
  const c = v.current!;
  return c.kind === 'question' ? { type: 'answer', node: c.node, value: c.answers[0].value } : { type: 'done', node: c.node };
};

class MemStorage implements Storage {
  private m = new Map<string, string>();
  get length() {
    return this.m.size;
  }
  clear() {
    this.m.clear();
  }
  getItem(k: string) {
    return this.m.get(k) ?? null;
  }
  key(i: number) {
    return [...this.m.keys()][i] ?? null;
  }
  removeItem(k: string) {
    this.m.delete(k);
  }
  setItem(k: string, v: string) {
    this.m.set(k, v);
  }
}

describe('sessions on the phone', () => {
  beforeEach(freshDb);

  it('saves, resumes and raises the revision on every step', async () => {
    const e = engine();
    const started = e.start(intake);
    const rec = await createSession(started, { lat: 1, lon: 2, accuracy_m: 5, at: 1 });
    expect(rec.revision).toBe(1);
    expect(rec.synced_revision).toBe(0);
    expect(rec.id).toMatch(/^[0-9a-f-]{36}$/);

    const next = e.apply(rec.session, step(rec.view));
    const saved = await saveStep(rec.id, next);
    expect(saved.revision).toBe(2);

    // Resume: what is stored replays to the same screen.
    const loaded = await getSession(rec.id);
    expect(loaded?.session.events.length).toBe(2);
    expect(JSON.stringify(e.replay(loaded!.session))).toBe(JSON.stringify(next.view));
    expect(loaded?.location).toEqual({ lat: 1, lon: 2, accuracy_m: 5, at: 1 });

    await setLocation(rec.id, { lat: 3, lon: 4, accuracy_m: 2, at: 2 });
    expect((await getSession(rec.id))?.revision).toBe(3);
  });

  it('refuses to replace a log with a shorter one (stale tab)', async () => {
    const e = engine();
    const started = e.start(intake);
    const rec = await createSession(started);
    const one = e.apply(rec.session, step(rec.view));
    await saveStep(rec.id, one);
    await expect(saveStep(rec.id, started)).rejects.toThrow(/shorter/);
  });

  it('lists newest first and tells listeners about changes', async () => {
    const e = engine();
    let changes = 0;
    const off = onLocalChange(() => changes++);
    const a = await createSession(e.start(intake));
    await new Promise((r) => setTimeout(r, 2));
    const b = await createSession(e.start(intake));
    off();
    expect((await listSessions()).map((s) => s.id)).toEqual([b.id, a.id]);
    expect(changes).toBe(2);
  });

  it('deletes outright when sync is off, and leaves an empty tombstone when it is on', async () => {
    const e = engine();
    const a = await createSession(e.start(intake), { lat: 1, lon: 1, accuracy_m: 1, at: 1 });
    const b = await createSession(e.start(intake));
    await deleteSession(a.id, false);
    await deleteSession(b.id, true);
    const all = await allSessionRecords();
    expect(all.map((r) => r.id)).toEqual([b.id]);
    expect(all[0].deleted).toBe(true);
    expect(all[0].session.events).toEqual([]);
    expect(all[0].revision).toBe(2);
    expect(await listSessions()).toEqual([]);
    expect(await getSession(b.id)).toBeUndefined();
  });

  it('exports plain JSON with the event log and the View', async () => {
    const e = engine();
    const rec = await createSession(e.start(intake), { lat: 1, lon: 2, accuracy_m: 3, at: 4 });
    const out = exportSessions(await listSessions());
    expect(out.format).toBe('trailmedic-sessions-v1');
    expect(out.sessions).toHaveLength(1);
    expect(out.sessions[0].id).toBe(rec.id);
    expect(out.sessions[0].session.events[0].type).toBe('start');
    expect(out.sessions[0].view.current?.node).toBe(rec.view.current?.node);
    expect(out.sessions[0]).not.toHaveProperty('synced_revision');
    // Round-trips through JSON.
    expect(JSON.parse(JSON.stringify(out))).toEqual(out);
  });
});

describe('contacts and older data', () => {
  beforeEach(freshDb);

  it('adds and removes contacts', async () => {
    const c = await addContact({ name: ' Sam ', phone: ' 555 ', relationship: '' });
    expect(c.name).toBe('Sam');
    expect(c).not.toHaveProperty('relationship');
    expect(await listContacts()).toHaveLength(1);
    await deleteContact(c.id, false);
    expect(await listContacts()).toHaveLength(0);
  });

  it('copies contacts from the previous version once, with new UUIDs', async () => {
    const ls = new MemStorage();
    ls.setItem('emergencyContacts', JSON.stringify([{ id: '1700000000', name: 'Pat', phone: '123', relationship: 'Friend' }, { name: '' }]));
    expect(await migrateLegacyContacts(ls)).toBe(1);
    expect(await migrateLegacyContacts(ls)).toBe(0);
    const [c] = await listContacts();
    expect(c.name).toBe('Pat');
    expect(c.id).toMatch(/^[0-9a-f-]{36}$/);
    expect(ls.getItem('emergencyContacts')).not.toBeNull();
  });

  it('counts and deletes old assessments only when asked', () => {
    const ls = new MemStorage();
    expect(legacyAssessmentCount(ls)).toBe(0);
    ls.setItem('injuryHistory', JSON.stringify([{ id: 'a' }, { id: 'b' }]));
    expect(legacyAssessmentCount(ls)).toBe(2);
    deleteLegacyAssessments(ls);
    expect(legacyAssessmentCount(ls)).toBe(0);
  });

  it('sync is off until turned on', async () => {
    expect(await getSyncSettings()).toEqual({ enabled: false });
    await updateSyncSettings({ enabled: true, accountId: 'x' });
    expect((await getSyncSettings()).enabled).toBe(true);
  });
});
