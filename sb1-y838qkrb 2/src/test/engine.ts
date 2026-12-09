// Test helpers: the real engine (wasm) and the real signed pack, loaded in Node.
// scripts/prepare-engine.sh (run by `npm test`) builds both.
import { readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { initSync, TrailMedicEngine } from '../engine/wasm/tm_wasm.js';
import type { EngineFactory } from '../engine/loader';

const APP = resolve(__dirname, '../..');

export const PUBKEY = readFileSync(resolve(APP, '.tm-build/pack.pubkey'), 'utf8').trim();

let initialised = false;
export function nodeFactory(): EngineFactory {
  if (!initialised) {
    initSync({ module: readFileSync(resolve(APP, 'src/engine/wasm/tm_wasm_bg.wasm')) });
    initialised = true;
  }
  return (bytes, key) => new TrailMedicEngine(bytes, key);
}

export function shippedPackBytes(): Uint8Array {
  const { hash } = JSON.parse(readFileSync(resolve(APP, 'public/packs/latest.json'), 'utf8')) as { hash: string };
  return new Uint8Array(readFileSync(resolve(APP, `public/packs/${hash}.json`)));
}

/** A fetch that serves /packs/* from public/packs, like the built app (or the service worker) would. */
export const packFetch: typeof fetch = async (input) => {
  const url = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
  const m = /\/packs\/([a-z0-9]+\.json)$/.exec(url);
  const file = m ? resolve(APP, 'public/packs', m[1]) : '';
  if (!m || !existsSync(file)) return new Response('not found', { status: 404 });
  return new Response(readFileSync(file), { status: 200, headers: { 'Content-Type': 'application/json' } });
};

/** A fetch with no network at all. */
export const offlineFetch: typeof fetch = async () => {
  throw new TypeError('Failed to fetch');
};

import { IDBFactory } from 'fake-indexeddb';
import { resetDbForTests } from '../storage/db';

/** A brand-new empty IndexedDB for the next test. */
export async function freshDb(): Promise<void> {
  await resetDbForTests();
  globalThis.indexedDB = new IDBFactory();
}
