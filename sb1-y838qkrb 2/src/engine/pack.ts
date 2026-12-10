// The compiled pack's content, read for display only (the Guides pages). The engine
// verifies the signature before this is ever parsed: `parsePackContent` is only called
// on bytes that a TrailMedicEngine accepted.

import type { Evacuate, Level, NodeKind, Review, Severity } from './types';

export interface PackSource {
  id: string;
  title: string;
  publisher?: string;
  edition?: string;
  url?: string;
  distribution?: string;
  use: 'ingest' | 'cite_only';
}

export interface PackCite {
  source: string;
  locator: string;
}

export interface PackAnswer {
  value: string;
  label: string;
  next: string;
  severity?: Severity;
  red_flag?: string;
  add_tags?: string[];
  worst?: boolean;
}

export interface PackRange {
  min_milli?: number;
  max_milli?: number;
  label?: string;
  next: string;
  severity?: Severity;
  red_flag?: string;
}

export interface PackNode {
  id: string;
  kind: NodeKind;
  level?: Level;
  review?: Review;
  text: string;
  cite?: PackCite[];
  asks?: string;
  unit?: string;
  answer?: PackAnswer[];
  range?: PackRange[];
  next?: string;
  bucket?: 'immediate' | 'assess' | 'next';
  evacuate?: Evacuate;
  recheck?: boolean;
  max_visits?: number;
  after_max?: string;
}

export interface PackProtocol {
  id: string;
  title: string;
  version: number;
  entry: string;
  triggers?: string[];
  priority: number;
  node: PackNode[];
}

export interface PackContent {
  format: number;
  source: PackSource[];
  protocol: PackProtocol[];
}

export interface CompiledPack {
  hash: string;
  key_id: string;
  sig: string;
  pack: PackContent;
}

/** Parse pack bytes that the engine has already verified. */
export function parsePackContent(bytes: Uint8Array): CompiledPack {
  const parsed = JSON.parse(new TextDecoder().decode(bytes)) as CompiledPack;
  if (!parsed || !parsed.pack || !Array.isArray(parsed.pack.protocol)) {
    throw new Error('pack content is not in the expected shape');
  }
  return parsed;
}

const SEVERITY_ORDER: Severity[] = ['minor', 'moderate', 'serious', 'critical'];
const EVAC_ORDER: Evacuate[] = ['none', 'self', 'soon', 'now'];

/** Highest severity any answer or range in the protocol can raise to (for the card colour). */
export function protocolMaxSeverity(p: PackProtocol): Severity {
  let max = 0;
  for (const n of p.node) {
    for (const a of n.answer ?? []) {
      if (a.severity) max = Math.max(max, SEVERITY_ORDER.indexOf(a.severity));
    }
    for (const r of n.range ?? []) {
      if (r.severity) max = Math.max(max, SEVERITY_ORDER.indexOf(r.severity));
    }
  }
  return SEVERITY_ORDER[max];
}

/** Most urgent evacuation any outcome of the protocol can reach. */
export function protocolMaxEvacuate(p: PackProtocol): Evacuate | null {
  let max = -1;
  for (const n of p.node) {
    if (n.kind === 'outcome' && n.evacuate) max = Math.max(max, EVAC_ORDER.indexOf(n.evacuate));
  }
  return max < 0 ? null : EVAC_ORDER[max];
}

/** Protocols in the order the engine would run them: priority, then id. */
export function sortedProtocols(pack: PackContent): PackProtocol[] {
  return [...pack.protocol].sort((a, b) => a.priority - b.priority || a.id.localeCompare(b.id));
}

/** Display a range bound stored in thousandths ("9000" -> "9"). */
export function fromMilli(m: number): string {
  const whole = m / 1000;
  return Number.isInteger(whole) ? String(whole) : whole.toFixed(3).replace(/0+$/, '');
}
