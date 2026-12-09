// Assessment sessions on the phone: the engine's event log plus the last View it rendered.

import type { SessionAndView } from '../engine/types';
import { db, newId, type GeoFix, type StoredSession } from './db';

type Listener = () => void;
const listeners = new Set<Listener>();

/** Called after any local change to sessions or contacts (the sync loop listens). */
export function onLocalChange(l: Listener): () => void {
  listeners.add(l);
  return () => listeners.delete(l);
}

export function notifyLocalChange(): void {
  for (const l of listeners) l();
}

export async function createSession(sv: SessionAndView, location?: GeoFix): Promise<StoredSession> {
  const now = Date.now();
  const rec: StoredSession = {
    id: newId(),
    created_at: now,
    updated_at: now,
    revision: 1,
    synced_revision: 0,
    session: sv.session,
    view: sv.view,
    ...(location ? { location } : {}),
  };
  await (await db()).add('sessions', rec);
  notifyLocalChange();
  return rec;
}

/**
 * Store the result of one more engine event. The stored log must be the one the new
 * log extends, so a stale tab can't overwrite a longer log with a shorter one.
 */
export async function saveStep(id: string, sv: SessionAndView): Promise<StoredSession> {
  const d = await db();
  const tx = d.transaction('sessions', 'readwrite');
  const cur = await tx.store.get(id);
  if (!cur || cur.deleted) throw new Error('session not found');
  if (sv.session.events.length < cur.session.events.length) {
    throw new Error('refusing to replace a session log with a shorter one');
  }
  const next: StoredSession = {
    ...cur,
    session: sv.session,
    view: sv.view,
    revision: cur.revision + 1,
    updated_at: Date.now(),
  };
  await tx.store.put(next);
  await tx.done;
  notifyLocalChange();
  return next;
}

/** Attach or replace the GPS fix. Counts as a change (revision goes up). */
export async function setLocation(id: string, location: GeoFix): Promise<void> {
  const d = await db();
  const tx = d.transaction('sessions', 'readwrite');
  const cur = await tx.store.get(id);
  if (!cur || cur.deleted) return;
  await tx.store.put({ ...cur, location, revision: cur.revision + 1, updated_at: Date.now() });
  await tx.done;
  notifyLocalChange();
}

export async function getSession(id: string): Promise<StoredSession | undefined> {
  const s = await (await db()).get('sessions', id);
  return s && !s.deleted ? s : undefined;
}

/** Visible sessions, newest change first. */
export async function listSessions(): Promise<StoredSession[]> {
  const all = await (await db()).getAllFromIndex('sessions', 'by_updated');
  return all.filter((s) => !s.deleted).reverse();
}

/** Every record including tombstones (for sync). */
export async function allSessionRecords(): Promise<StoredSession[]> {
  return (await db()).getAll('sessions');
}

/**
 * Delete a session. With `tombstone` (sync is on) the record stays, emptied and marked
 * deleted, until the server has been told; otherwise it is removed at once.
 */
export async function deleteSession(id: string, tombstone: boolean): Promise<void> {
  const d = await db();
  const tx = d.transaction('sessions', 'readwrite');
  const cur = await tx.store.get(id);
  if (cur) {
    if (tombstone) {
      await tx.store.put({
        ...cur,
        deleted: true,
        revision: cur.revision + 1,
        updated_at: Date.now(),
        session: { ...cur.session, events: [] },
        location: undefined,
      });
    } else {
      await tx.store.delete(id);
    }
  }
  await tx.done;
  notifyLocalChange();
}

export interface SessionExport {
  format: 'trailmedic-sessions-v1';
  exported_at: string;
  sessions: Array<Omit<StoredSession, 'synced_revision' | 'deleted'>>;
}

/** Plain JSON copy of sessions, for the person to keep or hand to a clinician. */
export function exportSessions(sessions: StoredSession[]): SessionExport {
  return {
    format: 'trailmedic-sessions-v1',
    exported_at: new Date().toISOString(),
    sessions: sessions
      .filter((s) => !s.deleted)
      .map((s) => ({
        id: s.id,
        created_at: s.created_at,
        updated_at: s.updated_at,
        revision: s.revision,
        session: s.session,
        view: s.view,
        ...(s.location ? { location: s.location } : {}),
      })),
  };
}

/** Offer a JSON file download (works offline; nothing is sent anywhere). */
export function downloadJson(filename: string, data: unknown): void {
  const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
