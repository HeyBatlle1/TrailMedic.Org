// Shapes of the JSON that crosses the wasm boundary. They mirror tm-engine's Rust types
// (crates/tm-engine/src/{session,view}.rs); the engine is the source of truth, these
// types only describe what it sends so the UI can render it.

export type Severity = 'minor' | 'moderate' | 'serious' | 'critical';
export type Evacuate = 'none' | 'self' | 'soon' | 'now';
export type Level = 'lay' | 'trained' | 'medic';
export type Review = 'unreviewed' | 'reviewed';
export type NodeKind = 'question' | 'action' | 'measure' | 'outcome';
export type AgeBand = 'infant' | 'child' | 'adult' | 'older_adult';

export interface Intake {
  /** true | false | null (unknown; the engine treats unknown as the worse case). */
  conscious: boolean | null;
  breathing: boolean | null;
  obvious_bleeding: boolean | null;
  age_band: AgeBand | null;
  tags: string[];
  /** Free text. Stored with the session; never used for any decision. */
  mechanism: string | null;
}

export type EngineEvent =
  | { type: 'start'; intake: Intake }
  | { type: 'answer'; node: string; value: string }
  | { type: 'measure'; node: string; value: number }
  | { type: 'done'; node: string }
  | { type: 'skip'; node: string };

/** The whole state of an assessment: an append-only event log. */
export interface Session {
  pack_hash: string;
  engine_version: string;
  events: EngineEvent[];
}

export interface AnswerView {
  value: string;
  label: string;
}

export interface CiteView {
  source: string;
  title: string;
  locator: string;
}

export interface CurrentView {
  protocol: string;
  protocol_title: string;
  node: string;
  kind: NodeKind;
  text: string;
  answers: AnswerView[];
  unit: string | null;
  evacuate: Evacuate | null;
  level: Level;
  review: Review;
  visit: number;
  max_visits: number | null;
  cite: CiteView[];
}

export type TrailEvent = 'answer' | 'measure' | 'done' | 'skip' | 'visit_limit';

export interface TrailItem {
  protocol: string;
  node: string;
  text: string;
  event: TrailEvent;
  value: string | null;
  outcome: string;
}

/** What the UI renders. Everything on the assessment screen comes from here. */
export interface View {
  severity_level: Severity;
  immediate_actions: string[];
  assessment_steps: string[];
  red_flags: string[];
  next_steps: string[];
  current: CurrentView | null;
  evacuate: Evacuate | null;
  trail: TrailItem[];
  done: boolean;
  pending_protocols: string[];
  pack_hash: string;
  engine_version: string;
}

export interface SessionAndView {
  session: Session;
  view: View;
}
