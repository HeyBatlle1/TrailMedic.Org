# TrailMedic rebuild plan

This file is the contract every lane builds against. If a lane needs to change it,
the lane says so in its report instead of editing it; the integrator (the thread
that owns this plan) makes the change so every lane sees the same contract.

## What exists today (main @ 3c915ed)

- React 18 + Vite PWA in `sb1-y838qkrb 2/`, deployed by Netlify to trailmedic.org.
- Every medical decision is one Gemini 2.0 Flash call (`src/services/googleAI.ts`)
  returning `{severity_level, immediate_actions, assessment_steps, red_flags, next_steps}`.
  The photo is captured but never sent. Nothing works offline except the shell.
- Two Google API keys are hard-coded in public source (`googleAI.ts`,
  `EmergencyLocationTracker.tsx`), so they are in git history too.
- Storage: localStorage first, optional Supabase (`emergency_assessments`,
  `emergency_contacts`, `chat_messages`, `profiles`, RLS on). `firestore.ts` and
  `config/firebase.ts` are dead code (firebase is not in package.json).
- `Guides.tsx`: ten static guides, several with clinical errors (see Packs lane).

## Principles (do not break)

1. **The engine decides; a model never does.** No model in triage, severity,
   step choice or step wording. MedGemma and Sonnet *explain and converse* about
   what the engine already chose, behind a deterministic output checker (see
   "Models" below). A model can suggest a fact; only the person's tap records it.
2. **Every instruction cites its source.** A step with no citation fails the pack build.
3. **Works with no signal.** The engine runs on the phone (WASM in the PWA today,
   native via uniffi later). The server is for sync and pack distribution only.
   No login ever gates the engine.
4. **Deterministic and replayable.** Same pack + same event log = same output,
   byte for byte. Sessions are an append-only event log.
5. **Lay people first.** Scope default (Bradlee can change it): content is written
   for an untrained bystander. Every step carries `level = "lay" | "trained" | "medic"`
   so responder packs can be added later without touching the engine.
6. **Nothing medical ships as reviewed until a clinician signs it.** Every node
   carries `review = "unreviewed"` until then, and the UI says so.
7. No Gemini, no Firestore, no API keys in the client. No open-weight models on
   Bradlee's Dell, ever (MedGemma included).

## Open questions kept visible

- **FDA device software.** Software that drives triage decisions for a specific
  patient can be a medical device. Whether TrailMedic stays inside FDA's general
  wellness / first-aid-education space or needs a regulatory read is unresolved.
  Needs a regulatory lawyer before public launch of the engine.
- **Clinical reviewer.** Nobody has reviewed any content yet.
- **2025 Ranger Handbook** distribution statement unverified; use the 2017 edition
  (public release) only.
- **medical-mcp-server** (his old ABCDE/wound/fracture logic) is gone from GitHub;
  if he has a local copy it can be mined for structure, not copied as content.

## Who it's for (Bradlee, Dec 9)

"This is a shit hits the fan situation ... it isn't a replacement for a doctor but
when there is no doctor you need one that knows their shit." The guidance has to be
expert-grade for the moment when no doctor is coming. Two consequences:

- Content is held to clinical-reviewer standard, not "general wellness" vagueness.
- Packs must cover the **no-evacuation case** (hours to days before help: prolonged
  casualty care), not only "evacuate now". Sources: JTS Prolonged Casualty Care CPG,
  USUHS layperson prolonged care guide. Wave 2 Packs work.

## Models: MedGemma and Sonnet

Both are explainers. Neither is ever on the path that picks a step, a severity or
an evacuation call; the app works fully with no model at all.

| | MedGemma (open weights, Google HAI-DEF) | Sonnet (Anthropic API, `claude-sonnet-5-5`) |
|---|---|---|
| When | No signal | Signal |
| Where it runs | On the field device: Raspberry Pi 5 kit or a phone with enough RAM, via llama.cpp, quantized 4B multimodal. **Never on Bradlee's Dell.** Dev testing only in a cloud box. | On tm-server (`POST /v1/explain`). The API key lives only on the server; the client never holds it. |
| Does | Explains the current step in plain words; answers "how do I..." about the current step; looks at the wound photo and *suggests* fact answers | Same jobs, better language; longer follow-up conversation |
| Never | Chooses steps, changes severity, says evacuation isn't needed, gives medicine doses | Same |

**How a model's answer reaches the screen** (crate `tm-guard`, Rust, deterministic,
shared by the WASM build and the server):

1. The model gets the current node, the trail, the pack's text for those nodes and the
   question. It must answer as JSON: `{explanation, refs: [node ids], suggested_facts:
   [{fact, value, evidence}]}`.
2. `tm-guard` rejects the answer unless: it parses; every `ref` is a node already on the
   trail or current; every suggested fact is a known fact with a legal value; the text
   passes the Eval lane's forbidden-advice lint; it has no medicine dose or number of
   units; it does not contradict the View (no "you don't need to evacuate" when
   `evacuate = now`, no lower severity words); length caps hold.
3. Rejected answers are dropped silently and the engine's own text stays on screen.
   Accepted explanations are labelled as explanation, under the engine's step, never
   in its place.
4. A suggested fact shows as a pre-highlighted answer; nothing is recorded until the
   person taps it. The event log records whether a tap followed a model suggestion.

Prompts are versioned files in the repo. The Eval lane adds a red-team set for
`tm-guard` (answers that try to change steps, dose, downplay, or inject).

Open: MedGemma's licence (Health AI Developer Foundations terms) has use limits that
must be read before shipping it in a product; and photo analysis of a wound is the
part most likely to draw FDA attention.

## Repository layout (rebuild/core)

```
Cargo.toml            workspace
crates/tm-engine      protocol engine: types, state machine, severity rules (no I/O)
crates/tm-packs       pack format: TOML source -> canonical JSON, validation, sign/verify, CLI `tm-pack`
crates/tm-wasm        wasm-bindgen wrapper over tm-engine + tm-packs for the PWA
crates/tm-server      axum backend: packs distribution, sync, accounts, Postgres via sqlx
crates/tm-guard       output checker for model answers (wave 2)
crates/tm-eval        scenario runner + safety lint over packs (Eval lane)
packs/sources.toml    source registry
packs/protocols/*.toml protocol source files
eval/scenarios/*.toml golden scenarios (input events -> expected output)
sb1-y838qkrb 2/       existing React app (frontend lane rewires it; folder not renamed,
                      because Netlify's base directory points at it)
```

Lanes own their folders. Only the integrator edits the root `Cargo.toml`,
this plan, and `.github/workflows/`.

## Pack format (source TOML)

`packs/sources.toml`:

```toml
[[source]]
id = "ranger-hb-2017"                     # stable id used in citations
title = "Ranger Handbook (TC 3-21.76)"
publisher = "US Army Maneuver Center of Excellence"
edition = "2017-04-26"
url = "https://..."
distribution = "Approved for public release; distribution is unlimited"
use = "ingest"                            # "ingest" (may paraphrase content) | "cite_only" (reference, no content taken)
```

`packs/protocols/<id>.toml`, one protocol per file:

```toml
[protocol]
id = "hemorrhage"
title = "Severe bleeding"
version = 1
entry = "hem_check_spurting"              # first node
triggers = ["injury:bleeding"]            # intake tags that queue this protocol
priority = 10                             # lower runs first; primary survey = 0

[[node]]
id = "hem_check_spurting"
kind = "question"                         # question | action | measure | outcome
level = "lay"
review = "unreviewed"
text = "Is blood spurting, pouring, or soaking through clothing quickly?"
cite = [{ source = "tccc-2024", locator = "Guidelines, Massive hemorrhage, para 1" }]
  [[node.answer]]
  value = "yes"
  label = "Yes"
  next = "hem_pressure"
  severity = "critical"                   # optional escalation; severity only rises
  red_flag = "Life-threatening bleeding"  # optional, added to red_flags
  [[node.answer]]
  value = "no"
  label = "No"
  next = "hem_minor"

[[node]]
id = "hem_pressure"
kind = "action"
level = "lay"
review = "unreviewed"
text = "Press hard directly on the wound with both hands or a folded cloth. Do not let up to look."
cite = [...]
next = "hem_recheck"                      # action: single next
bucket = "immediate"                      # immediate | assess | next — maps to the old UI lists

[[node]]
id = "hem_rate"
kind = "measure"
unit = "breaths_per_min"
text = "Count breaths for 30 seconds and double it."
  [[node.range]]                          # ranges are checked in order, first match wins
  max = 9
  next = "..."
  severity = "critical"

[[node]]
id = "hem_done"
kind = "outcome"
text = "..."
evacuate = "now"                          # now | soon | self | none
```

Validation (`tm-pack build`, a build failure, not a warning):
- every node has >= 1 `cite`, each citing a known source id; `cite_only` sources may be cited, never quoted
- every `next` resolves inside the protocol; every node reachable from `entry`
- no cycles except via nodes marked `recheck = true`, each with `max_visits`
- every protocol ends in at least one `outcome`
- `level` and `review` present on every node
- ids are `[a-z0-9_]+`, unique per pack

### Facts: what a question asks about

Every `question` and `measure` node names the patient fact it asks about:
`asks = "bleeding.severe"`. Facts live in `packs/facts.toml` (owned by the Packs
lane; the starting list below is fixed so Eval can write scenarios in parallel).
Because questions are keyed to facts, a test scenario is a simulated patient (a
fact sheet), not a script of node ids, and survives content rewrites.

```toml
[[fact]]
key = "bleeding.severe"
kind = "bool"            # bool -> answers yes | no | unsure ; enum -> listed values + unsure ; number -> measure
text = "Blood spurting, pouring, or soaking through clothing quickly"
```

Rules: every `question` node offers an `unsure` answer, and `unsure` must route to
the same branch as the worse answer (validator checks it lands on the same `next`
as the answer with the highest `severity`). Answer `value` for bool facts is
`yes | no | unsure`.

Starting fact vocabulary:

| key | kind | values / unit |
|---|---|---|
| scene.safe | bool | |
| responsive | bool | responds to voice or touch |
| breathing.normal | bool | |
| breathing.rate | number | breaths_per_min |
| airway.choking | bool | can't speak/cough/breathe, hands at throat |
| bleeding.severe | bool | |
| bleeding.location | enum | limb, junctional, torso, head_neck |
| bleeding.controlled | bool | after firm direct pressure |
| shock.signs | bool | pale/cold/clammy skin, fast weak pulse, confused or very drowsy |
| mental.altered | bool | confused, drowsy, not acting normally |
| head.injury | bool | blow to head |
| spine.mechanism | bool | fall above standing height, high-speed impact, diving |
| fracture.deformity | bool | |
| fracture.open | bool | bone through skin or wound over the break |
| limb.circulation_ok | bool | below the injury: warm, normal color, can feel touch |
| burn.large | bool | larger than the person's palm x 10, or circles a limb |
| burn.face_airway | bool | face, neck, singed nose hair, hoarse voice |
| cold.shivering | bool | |
| cold.signs_severe | bool | shivering stopped while still cold, confused, stumbling |
| heat.signs | bool | hot skin, heavy sweating or none, cramps, headache |
| heat.mental_altered | bool | confused, collapsed, seizure in the heat |
| bite.snake | bool | |
| bite.swelling_spreading | bool | |
| allergy.severe_signs | bool | swelling face/tongue, wheeze, trouble breathing after exposure |
| allergy.has_epinephrine | bool | the person's own prescribed auto-injector is present |
| age_band | enum | infant, child, adult, older_adult (intake) |

Protocol ids (Packs lane writes them; Eval expects these names): `primary_survey`,
`hemorrhage`, `shock`, `choking`, `unresponsive`, `head_spine`, `fracture`,
`burns`, `hypothermia`, `heat_illness`, `envenomation`, `anaphylaxis`.

Compiled form: canonical JSON (keys sorted, no insignificant whitespace), SHA-256
over those bytes is the **pack hash**, Ed25519 signature over the hash. A compiled
pack is `{ "pack": {...}, "hash": "<hex>", "sig": "<hex>", "key_id": "<hex>" }`.
The engine refuses an unsigned or badly signed pack unless built with the
`dev-unsigned` feature (tests only).

## Engine API (tm-engine, pure, no I/O, no clock, no randomness)

```rust
pub struct Pack { /* validated, verified */ }
pub struct Intake { conscious: Option<bool>, breathing: Option<bool>, obvious_bleeding: Option<bool>,
                    age_band: Option<AgeBand>, tags: Vec<String> /* e.g. "injury:bleeding" */,
                    mechanism: Option<String> /* free text, stored, NEVER used for decisions */ }
pub enum Event { Start(Intake), Answer { node: NodeId, value: String },
                 Measure { node: NodeId, value: f64 }, Done { node: NodeId }, Skip { node: NodeId } }
pub struct Session { pack_hash, engine_version, events: Vec<Event> }   // the whole state
pub fn replay(pack: &Pack, session: &Session) -> Result<View, EngineError>;
pub fn apply(pack: &Pack, session: Session, ev: Event) -> Result<(Session, View), EngineError>;
```

Protocol scheduling: on `Start`, the engine always queues the primary survey
protocol (`priority = 0`, id `primary_survey`), then every protocol whose
`triggers` match intake tags or answers, ordered by `priority` then id.
Answers may add tags (`add_tags = [...]`) that queue more protocols.

`View` (what the UI renders; superset of the old Gemini JSON so `TriageResult.tsx`
keeps working):

```json
{
  "severity_level": "critical|serious|moderate|minor",
  "immediate_actions": ["..."], "assessment_steps": ["..."],
  "red_flags": ["..."], "next_steps": ["..."],
  "current": { "node": "id", "kind": "question", "text": "...", "answers": [...], "level": "lay",
               "review": "unreviewed", "cite": [{ "source": "...", "title": "...", "locator": "..." }] },
  "evacuate": "now|soon|self|none|null",
  "trail": [ { "node": "id", "text": "...", "outcome": "..." } ],
  "pack_hash": "...", "engine_version": "..."
}
```

Severity starts at `minor` and only rises. Unknown intake on conscious/breathing
is treated as the worse case for scheduling (primary survey asks it first).

## Backend (tm-server)

- axum, sqlx + Postgres, migrations in `crates/tm-server/migrations/`.
- `GET /health`, `GET /v1/packs/latest` (manifest: hash, version, key_id, url),
  `GET /v1/packs/{hash}` (compiled signed pack, immutable, long cache).
- Sync: `PUT /v1/sessions/{uuid}` (client-generated UUID, body = Session event log +
  client-rendered View summary), `GET /v1/sessions?since=` ; contacts CRUD.
  Server re-runs `replay` on upload and stores the server-computed View; a mismatch
  with the client's View is logged as an engine-divergence event (that is a bug signal).
- Accounts: optional. Anonymous use never touches the server. Accounts are WebAuthn
  passkeys (webauthn-rs); sessions are short-lived signed tokens. No passwords, no email.
- Sensitive data: session event logs and locations encrypted at rest with a
  per-account data key (envelope encryption; master key from env). Logs never contain
  event payloads or locations.
- The only model call is `POST /v1/explain` (Sonnet), whose answer passes `tm-guard`
  before it is returned. Nothing medical is decided server-side.

## Lanes

| Lane | Branch | Owns | Depends on |
|---|---|---|---|
| Engine | `lane/engine` | crates/tm-engine, crates/tm-packs, crates/tm-wasm | this plan |
| Packs | `lane/packs` | packs/, docs/CLINICAL-REVIEW.md | this plan (format) |
| Backend | `lane/backend` | crates/tm-server | this plan; tm-engine for replay (stub until merged) |
| Eval | `lane/eval` | eval/, crates/tm-eval | this plan (codes against its own `Engine` trait; integrator wires tm-engine) |
| Frontend | `lane/frontend` | `sb1-y838qkrb 2/` | engine + wasm merged (wave 2) |
| Guard | `lane/guard` | crates/tm-guard, prompts/, server `/v1/explain` | engine + eval merged (wave 2) |

Each lane: work in its own clone, branch from `rebuild/core`, `cargo test` (or
`npm run build`) green before push, open a PR into `rebuild/core`. The integrator
reviews and merges lane PRs into `rebuild/core`. The final PR `rebuild/core -> main`
is Bradlee's to merge (merging main redeploys trailmedic.org).
