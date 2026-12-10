// A typed wrapper over the wasm TrailMedicEngine. All decisions are made inside the
// engine; this file only turns JSON strings into objects and thrown errors into
// EngineError with the engine's stable code.

import type { EngineEvent, Intake, Session, SessionAndView, View } from './types';

/** The methods of the wasm class this app uses (see crates/tm-wasm/README.md). */
export interface WasmEngine {
  readonly packHash: string;
  start(intakeJson: string): string;
  apply(sessionJson: string, eventJson: string): string;
  replay(sessionJson: string): string;
  free(): void;
}

/** Error codes the engine throws. `stale_node` means a late or double tap. */
export type EngineErrorCode =
  | 'stale_node'
  | 'unknown_node'
  | 'unknown_answer'
  | 'wrong_event'
  | 'bad_measure'
  | 'not_started'
  | 'already_started'
  | 'finished'
  | 'pack_mismatch'
  | 'bad_json'
  | 'input_too_large'
  | 'bad_intake'
  | 'pack_bad_signature'
  | 'pack_hash_mismatch'
  | 'pack_key_mismatch'
  | 'pack_not_canonical'
  | 'pack_malformed'
  | 'pack_invalid'
  | 'pack_too_large'
  | 'bad_key'
  | 'internal'
  | 'unknown';

export class EngineError extends Error {
  readonly code: EngineErrorCode;
  constructor(code: EngineErrorCode, message: string) {
    super(message);
    this.name = 'EngineError';
    this.code = code;
  }
}

/** Turn whatever the wasm module threw into an EngineError. */
export function toEngineError(e: unknown): EngineError {
  if (e instanceof EngineError) return e;
  const raw = e instanceof Error ? e.message : String(e);
  try {
    const parsed = JSON.parse(raw) as { code?: string; message?: string };
    if (parsed && typeof parsed.code === 'string') {
      return new EngineError(parsed.code as EngineErrorCode, parsed.message ?? parsed.code);
    }
  } catch {
    // not JSON: fall through
  }
  return new EngineError('unknown', raw);
}

function call<T>(f: () => string): T {
  let out: string;
  try {
    out = f();
  } catch (e) {
    throw toEngineError(e);
  }
  return JSON.parse(out) as T;
}

export class EngineClient {
  private readonly inner: WasmEngine;
  readonly packHash: string;

  constructor(inner: WasmEngine) {
    this.inner = inner;
    this.packHash = inner.packHash;
  }

  start(intake: Intake): SessionAndView {
    return call(() => this.inner.start(JSON.stringify(intake)));
  }

  apply(session: Session, event: EngineEvent): SessionAndView {
    return call(() => this.inner.apply(JSON.stringify(session), JSON.stringify(event)));
  }

  replay(session: Session): View {
    return call(() => this.inner.replay(JSON.stringify(session)));
  }

  free(): void {
    this.inner.free();
  }
}
