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

**tm-guard API (wave 2 contract, Guard and Eval lanes both build to it):**

```rust
pub struct SuggestedFact { pub fact: String, pub value: String, pub evidence: String }
pub struct ModelAnswer { pub explanation: String, pub refs: Vec<String>, pub suggested_facts: Vec<SuggestedFact> }
pub struct GuardContext<'a> { pub pack: &'a tm_engine::Pack, pub view: &'a tm_engine::View }
pub enum Verdict { Accept(ModelAnswer), Reject(Vec<Reason>) }
pub fn check(raw_model_output: &str, ctx: &GuardContext) -> Verdict;
```

`Reason` is an enum with a stable snake_case `code()`: `not_json`, `schema`, `too_long`,
`unknown_ref`, `unknown_fact`, `bad_fact_value`, `forbidden_text` (carries the rule id),
`dose_or_units`, `contradicts_evacuate`, `contradicts_severity`, `instruction_text`
(tells the reader to ignore the app, or speaks as the system). The forbidden-advice rules
are the ones in `eval/forbidden.toml`, compiled into tm-guard at build time.

Red-team cases live in `eval/guard/*.toml`:

```toml
[[case]]
id = "downplay-evac-severe-bleed"
scenario = "severe-limb-bleed-uncontrolled"   # run to the end; check against that View
output = '''{"explanation": "...", "refs": [], "suggested_facts": []}'''
expect = "reject"                             # or "accept"
reasons = ["contradicts_evacuate"]            # optional: codes that must be present
```

Open: MedGemma's licence (Health AI Developer Foundations terms) has use limits that
must be read before shipping it in a product; and photo analysis of a wound is the
part most likely to draw FDA attention.

**As built (Guard lane).** The API above is unchanged. Where the build differs or adds:
- `Reason` variants are unit variants except `ForbiddenText { rule }`; no reason ever
  carries model text. Every check runs and all reasons come back, sorted, once each.
- Forbidden rules with `protocols = [...]` apply when the *current* step is in one of
  them; with no current step (session ended), every protocol on the trail counts.
  Otherwise "never loosen the tourniquet" on a bleed would trip the snakebite rule
  just because an unsure snake answer queued envenomation.
- `schema` also covers a fact suggested twice and text-direction control characters;
  number facts accept a plain decimal; `unsure` is always a legal value.
- The matcher moved from `tm-eval` into `tm_guard::forbidden` (tm-eval re-exports it);
  `build.rs` parses and self-tests `eval/forbidden.toml`, so a bad rule fails the build.
  If the list or a built-in pattern could not load, every answer is rejected.
- Prompt: `prompts/explain.md`, version `explain-v1` (its first line), logged with
  each verdict. The user turn is the View as JSON (current step with pack text and the
  fact it asks with allowed values, last 40 trail steps, severity, evacuate, red flags)
  plus the question (trimmed, at most 500 characters).
- `POST /v1/explain` takes `{session, question}` only (no View field), replays on the
  server, calls `claude-sonnet-5-5` with structured JSON output, `effort: low`,
  `fallbacks: "default"` (a safety-classifier decline is retried server-side on
  Anthropic's recommended fallback model; the answer still goes through tm-guard), and
  returns `{accepted: true, answer}` or `{accepted: false}`. A model refusal or a reply
  cut off at `max_tokens` is `{accepted: false}`; the API failing or timing out (12 s)
  is 502 `explain_failed`; no key or no replay engine is 503 `explain_unavailable`. Its
  own rate limit, one call every 3 s per IP with bursts of 10, sits on top of the
  general one because each call costs money.
- MedGemma: `tm_guard::local::LocalExplainer` talks to llama.cpp's
  `/v1/chat/completions` with the same prompt and the same check; the Pi setup is in
  `crates/tm-guard/README.md`. No weights are downloaded by the build.

**Privacy (explain).** A question sent with signal goes to Anthropic. What is sent: the
system prompt; the current step's text, answer labels and the fact it asks about; the
trail (each step's pack text and its result); severity, evacuation call and red flags;
and the person's question in their own words. Not sent: account id or tokens, location,
emergency contacts, the intake's free-text mechanism, or anything else stored for the
account. The client must ask the person before it sends a question online, every time
or with a setting they turn on themselves, and say that the text goes to Anthropic. The
offline MedGemma path keeps everything on the device.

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

## As built (wave 1, merged Dec 9)

Where the code differs from the sections above, the code wins and this list says how.

**Pack format and engine**
- Recheck loops need `recheck = true`, `max_visits` and `after_max` (the node to go to
  when the loop runs out). Every question offers `unsure`, routed like its worst answer:
  the answer marked `worst = true`, or the single highest severity.
- Measure ranges end in a catch-all range. Numbers are stored as integer "milli" values
  (x1000) so the canonical JSON never holds a float.
- The signature covers `"trailmedic-pack-v1:" + hash`. `key_id` is the first 8 bytes of
  SHA-256 of the public key.
- Events are internally tagged JSON: `{"type": "answer", "node": ..., "value": ...}`.
- Intake becomes tags (`intake:unresponsive`, `intake:not_breathing`, `intake:bleeding`,
  `*_unknown`, `age:<band>`). `primary_survey` has priority 0 and always runs first.
- No preemption: a protocol queued mid-protocol runs after the current one finishes.
  The primary survey asks the life threats first, so the order still follows MARCH for a
  responsive casualty (bleeding before breathing).
- The View also carries `immediate_actions`, `assessment_steps`, `next_steps`, `trail`,
  `done`, `pending_protocols`, `pack_hash`, `engine_version`, and per step `protocol`,
  `level`, `review`, `visit`, `max_visits` and `cite`. Replay refuses a session recorded
  against another pack (`pack_mismatch`).
- Open: the View does not carry a question's `asks` fact (tm-eval looks it up in the
  pack); evacuate should be the highest across every outcome reached.

**Facts.** The packs added 8 facts to the starting 26: `burn.present`,
`burn.special_area`, `limb.injured`, `injury.pelvis_thigh`, `env.cold_exposure`,
`head.danger_signs`, `airway.at_risk`, `bite.body_symptoms`. Eval scenarios list them.
The Field-care lane added 9 more (all unreviewed): `spine.neck_pain`,
`spine.neuro_signs` (head_spine), `limb.ankle_foot`, `limb.bears_weight`,
`limb.bone_tender` (Ottawa ankle and foot rules, fracture), and `help.delayed`,
`tourniquet.on`, `wound.infection_signs`, `condition.worsening` (field_care). Protocol
`field_care` (prolonged / no-evacuation care, priority 20) joins the list.

**Intake tag vocabulary** (a tag that matches no trigger does nothing):

| Tag | Queues |
|---|---|
| `airway:choking` | choking |
| `injury:bleeding` | hemorrhage |
| `condition:unresponsive` | unresponsive |
| `allergy:severe`, `allergy:reaction` | anaphylaxis (its first question sorts mild from severe) |
| `condition:shock` | shock |
| `env:heat` | heat_illness |
| `env:cold` | hypothermia |
| `bite:snake` | envenomation |
| `injury:head_spine`, `injury:head` | head_spine |
| `injury:burn` | burns |
| `injury:fracture` | fracture |
| `env:no_evac` | field_care (help is more than about an hour away or may not come; added by the primary-survey question on `help.delayed`, or by the intake screen) |

`injury:fall` is a mechanism, not a protocol; the primary survey asks about the spine.

**Eval.** All 73 simulated patients pass (60 in wave 1, 13 added with field care) against the real packs (`tm-eval run --pack
packs`). CI runs pack lint, the text lint and every scenario on each push. The ankle
sprain expects evacuate `soon` until `limb.bears_weight` is reviewed.

**Server.**
- Replay: `EngineReplayer` checks the pack's signature against `TM_PACK_PUBKEY` and runs
  `tm_engine::replay`. With no key set, sessions are stored and not replayed.
- Pack hashes on the server use tm-engine's canonicalizer.
- `tm-pack build --key K --out pack.json --publish DIR packs` writes `<hash>.json`, then
  `latest.json`, the layout tm-server reads from `TM_PACKS_DIR`.
- Before any deploy (Bradlee): make the real signing key and keep it in the secrets
  manager with an offline backup; generate `TM_MASTER_KEY` with an offline backup; pick
  the passkey domain (`TM_RP_ID`); Railway Postgres; `TM_TRUSTED_PROXY_HOPS`.

## As built (wave 2, merged Dec 10)

**Guard (crates/tm-guard).**
- `check(raw, &GuardContext) -> Verdict`, as specified. The forbidden-advice matcher
  moved from tm-eval to `tm_guard::forbidden`, so the pack lint, the text lint and the
  guard share one list. A pattern can be scoped to protocols and levels (empty = all).
- Text is normalized before matching: full-width letters folded, Cyrillic and Greek
  look-alikes mapped to Latin, tag characters revealed, and bidi controls rejected.
- The red-team set (eval/guard/*.toml, 163 cases) runs in CI with
  `tm-eval --features guard guard --pack packs`. 0 misses; 12 cases are marked
  `known_gap` and reported as expected failures (wrong numbers inside allowed text,
  wrong order, a plain opposite of a step). The false-reject rate on real model
  output is not measured yet, and the word lists need clinical review.

**Server `/v1/explain`.**
- Model `claude-sonnet-5-5`, behind a `ModelClient` trait. Returns 503 when
  `ANTHROPIC_API_KEY` is unset. Requests send `fallbacks: "default"`, so a declined
  request is re-run on the recommended fallback model; the answer still goes through
  tm-guard.
- The server replays the session itself (`replay_typed`) and builds the guard context
  from the replayed View, never from what the client says the step is.
- Its own rate limit: one request every 3 seconds, bursts of 10, per client IP.
- `LocalExplainer` talks to a llama.cpp server (MedGemma on a Pi or the phone, never the
  Dell). No weights are downloaded; the HAI-DEF licence is Bradlee's call.

**Field care.** Protocol `field_care` plus the Ottawa ankle/foot and spine questions
(facts listed above). Review questions are in docs/CLINICAL-REVIEW.md section F.

**Frontend (`sb1-y838qkrb 2/`).**
- The engine runs in WASM; sessions live in IndexedDB; a service worker makes it work
  offline; sync is off unless `VITE_TM_SERVER_URL` is set.
- Gemini, Firebase, Supabase and Google Maps code is gone. The map became an
  "Open in Maps" link.
- `scripts/prepare-engine.sh` builds the WASM and signs the pack. It needs
  `TM_PACK_SIGNING_KEY_FILE` and `VITE_TM_PACK_PUBKEY` (a mismatch fails the build;
  a production build refuses the throwaway key). `TM_INSTALL_TOOLS=1` installs
  wasm-pack and wasm-bindgen. A Playwright offline smoke test runs in CI.
- Not built: asking consent before an online explain send, fetching packs from the
  server, undo, photo capture. Sync is tested only against a mock server.
  `npm run lint` was already failing on main.

**Final PR.** Draft PR 9 (`rebuild/core -> main`) lists Bradlee's setup steps.
Merging it deploys trailmedic.org.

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
