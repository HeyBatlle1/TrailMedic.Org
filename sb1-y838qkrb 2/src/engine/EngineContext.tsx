import React, { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';
import type { EngineClient } from './engine';
import type { CompiledPack } from './pack';
import { engineForStoredPack, loadEngine, type EngineFactory, type LoadResult } from './loader';

export const PACK_PUBKEY: string = import.meta.env.VITE_TM_PACK_PUBKEY ?? '';

type State =
  | { status: 'loading' }
  | { status: 'error'; error: string }
  | { status: 'ready'; engine: EngineClient; pack: CompiledPack; source: LoadResult['source']; shippedError?: string };

export type EngineState = State & {
  /** An engine for another pack hash, if this phone has that pack (for old sessions). */
  engineFor: (packHash: string) => Promise<EngineClient | undefined>;
};

const Ctx = createContext<EngineState | undefined>(undefined);

/** The browser's way to get the wasm engine: load the module once, then build engines. */
async function browserFactory(): Promise<EngineFactory> {
  const mod = await import('./wasm/tm_wasm.js');
  await mod.default();
  return (bytes, key) => new mod.TrailMedicEngine(bytes, key);
}

export const EngineProvider: React.FC<{
  children: React.ReactNode;
  /** Tests inject a factory (Node loads the wasm with initSync). */
  factory?: () => Promise<EngineFactory>;
  pubkey?: string;
  fetchImpl?: typeof fetch;
}> = ({ children, factory, pubkey = PACK_PUBKEY, fetchImpl }) => {
  const [state, setState] = useState<State>({ status: 'loading' });
  const factoryRef = useRef<EngineFactory | null>(null);
  const others = useRef(new Map<string, EngineClient>());

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const f = await (factory ?? browserFactory)();
        factoryRef.current = f;
        const loaded = await loadEngine({ pubkey, factory: f, fetchImpl });
        if (cancelled) return;
        setState({
          status: 'ready',
          engine: loaded.client,
          pack: loaded.pack,
          source: loaded.source,
          shippedError: loaded.shippedError,
        });
      } catch (e) {
        if (!cancelled) setState({ status: 'error', error: e instanceof Error ? e.message : String(e) });
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [factory, pubkey, fetchImpl]);

  const engineFor = useCallback(
    async (packHash: string) => {
      if (state.status === 'ready' && state.engine.packHash === packHash) return state.engine;
      const cached = others.current.get(packHash);
      if (cached) return cached;
      if (!factoryRef.current) return undefined;
      const loaded = await engineForStoredPack(packHash, { pubkey, factory: factoryRef.current, fetchImpl });
      if (loaded) others.current.set(packHash, loaded.client);
      return loaded?.client;
    },
    [state, pubkey, fetchImpl],
  );

  return <Ctx.Provider value={{ ...state, engineFor }}>{children}</Ctx.Provider>;
};

export function useEngine(): EngineState {
  const v = useContext(Ctx);
  if (!v) throw new Error('useEngine must be used inside EngineProvider');
  return v;
}
