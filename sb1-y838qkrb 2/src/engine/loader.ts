// Loads the engine and the signed pack.
//
// The pack the app was built with sits at /packs/latest.json -> /packs/<hash>.json and is
// precached by the service worker, so this works with no signal. Every pack that loads is
// also kept in IndexedDB by hash: if the shipped pack ever fails to load, the last good
// one is used, and a session recorded under an older pack can still be replayed.
//
// A pack is only used after the engine has checked its signature against the public key
// baked into this build (VITE_TM_PACK_PUBKEY). The key is never read from the network.

import { EngineClient, EngineError, toEngineError, type WasmEngine } from './engine';
import { parsePackContent, type CompiledPack } from './pack';
import { db, kvGet, kvSet } from '../storage/db';

export type EngineFactory = (packBytes: Uint8Array, pubkeyHex: string) => WasmEngine;

export interface LoadedEngine {
  client: EngineClient;
  pack: CompiledPack;
}

export interface LoadOptions {
  pubkey: string;
  factory: EngineFactory;
  fetchImpl?: typeof fetch;
  base?: string;
}

const CURRENT_KEY = 'current_pack_hash';

export function isPubkey(s: string | undefined): s is string {
  return typeof s === 'string' && /^[0-9a-f]{64}$/.test(s);
}

function construct(bytes: Uint8Array, opts: LoadOptions): LoadedEngine {
  let inner: WasmEngine;
  try {
    inner = opts.factory(bytes, opts.pubkey);
  } catch (e) {
    throw toEngineError(e);
  }
  // Parse for display only after the engine accepted the bytes.
  return { client: new EngineClient(inner), pack: parsePackContent(bytes) };
}

async function rememberPack(hash: string, bytes: Uint8Array): Promise<void> {
  const d = await db();
  if (!(await d.getKey('packs', hash))) {
    await d.put('packs', { hash, bytes, saved_at: Date.now() });
  }
  await kvSet(CURRENT_KEY, hash);
}

async function fetchShippedPack(opts: LoadOptions): Promise<Uint8Array> {
  const f = opts.fetchImpl ?? fetch;
  const base = opts.base ?? '/packs';
  const latest = await f(`${base}/latest.json`, { cache: 'no-cache' });
  if (!latest.ok) throw new Error(`latest.json: HTTP ${latest.status}`);
  const { hash } = (await latest.json()) as { hash?: string };
  if (typeof hash !== 'string' || !/^[0-9a-f]{64}$/.test(hash)) throw new Error('latest.json has no valid hash');
  const res = await f(`${base}/${hash}.json`);
  if (!res.ok) throw new Error(`pack ${hash}: HTTP ${res.status}`);
  return new Uint8Array(await res.arrayBuffer());
}

function describe(e: unknown): string {
  if (e instanceof EngineError) return `${e.code}: ${e.message}`;
  return e instanceof Error ? e.message : String(e);
}

export interface LoadResult extends LoadedEngine {
  /** "shipped": the pack built into this app. "stored": the last good pack from this phone. */
  source: 'shipped' | 'stored';
  /** Why the shipped pack was not used, when source is "stored". */
  shippedError?: string;
}

export async function loadEngine(opts: LoadOptions): Promise<LoadResult> {
  if (!isPubkey(opts.pubkey)) {
    throw new Error('This build has no valid pack public key (VITE_TM_PACK_PUBKEY).');
  }
  let shippedError: string | undefined;
  try {
    const bytes = await fetchShippedPack(opts);
    const loaded = construct(bytes, opts);
    await rememberPack(loaded.client.packHash, bytes);
    return { ...loaded, source: 'shipped' };
  } catch (e) {
    shippedError = describe(e);
  }
  const hash = await kvGet<string>(CURRENT_KEY);
  const stored = hash ? await (await db()).get('packs', hash) : undefined;
  if (!stored) {
    throw new Error(`No usable protocol pack on this phone (${shippedError}).`);
  }
  return { ...construct(stored.bytes, opts), source: 'stored', shippedError };
}

/**
 * An engine for a specific pack hash, from packs kept on this phone. Used to replay a
 * session recorded under a pack other than the current one. Undefined if this phone
 * never had that pack.
 */
export async function engineForStoredPack(hash: string, opts: LoadOptions): Promise<LoadedEngine | undefined> {
  const stored = await (await db()).get('packs', hash);
  if (!stored) return undefined;
  try {
    return construct(stored.bytes, opts);
  } catch {
    return undefined;
  }
}
