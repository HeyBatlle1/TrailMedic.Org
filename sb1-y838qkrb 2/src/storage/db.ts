// On-phone storage (IndexedDB). Everything the app keeps lives here and nowhere else
// unless the person turns sync on.

import { openDB, type DBSchema, type IDBPDatabase } from 'idb';
import type { Session, View } from '../engine/types';

export interface GeoFix {
  lat: number;
  lon: number;
  accuracy_m: number;
  /** When the fix was taken (ms since epoch). */
  at: number;
}

export interface StoredSession {
  /** Client-made UUID, also the id on the server. */
  id: string;
  created_at: number;
  updated_at: number;
  /** Goes up by one on every local change. The server keeps the highest. */
  revision: number;
  /** Highest revision the server has confirmed (0 = never uploaded). */
  synced_revision: number;
  /** The engine's event log: the whole state. */
  session: Session;
  /** The View the engine rendered after the last event, kept for lists and read-only display. */
  view: View;
  location?: GeoFix;
  /** Deleted here, waiting to tell the server. Never shown. */
  deleted?: boolean;
}

export interface StoredContact {
  id: string;
  name: string;
  phone: string;
  relationship?: string;
  revision: number;
  synced_revision: number;
  updated_at: number;
  deleted?: boolean;
}

export interface StoredPack {
  hash: string;
  bytes: Uint8Array;
  saved_at: number;
}

interface TrailMedicDB extends DBSchema {
  sessions: { key: string; value: StoredSession; indexes: { by_updated: number } };
  contacts: { key: string; value: StoredContact };
  packs: { key: string; value: StoredPack };
  kv: { key: string; value: unknown };
}

export const DB_NAME = 'trailmedic';
const DB_VERSION = 1;

let dbPromise: Promise<IDBPDatabase<TrailMedicDB>> | null = null;

export function db(): Promise<IDBPDatabase<TrailMedicDB>> {
  if (!dbPromise) {
    dbPromise = openDB<TrailMedicDB>(DB_NAME, DB_VERSION, {
      upgrade(d) {
        const s = d.createObjectStore('sessions', { keyPath: 'id' });
        s.createIndex('by_updated', 'updated_at');
        d.createObjectStore('contacts', { keyPath: 'id' });
        d.createObjectStore('packs', { keyPath: 'hash' });
        d.createObjectStore('kv');
      },
    });
  }
  return dbPromise;
}

/** Tests only: drop the cached connection so a fresh fake IndexedDB can be used. */
export async function resetDbForTests(): Promise<void> {
  if (dbPromise) (await dbPromise).close();
  dbPromise = null;
}

export async function kvGet<T>(key: string): Promise<T | undefined> {
  return (await (await db()).get('kv', key)) as T | undefined;
}

export async function kvSet(key: string, value: unknown): Promise<void> {
  await (await db()).put('kv', value, key);
}

export async function kvDelete(key: string): Promise<void> {
  await (await db()).delete('kv', key);
}

export function newId(): string {
  return crypto.randomUUID();
}
