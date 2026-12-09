# tm-engine

The part of TrailMedic that decides what to show next. It replaces the single Gemini
call. Given a pack (the protocols, written as data) and what the person has tapped so
far, it works out the next step, how serious things are, the red flags, and whether to
get out. No model is involved anywhere in that.

It is a plain Rust library with no I/O: it never reads a file, the network, the clock
or a random number. That is what lets the same code run on a phone with no signal
(as WebAssembly in the PWA), on the server (to check uploaded sessions), and in tests,
and give the same answer everywhere.

## The pieces

| File | What it is |
|---|---|
| `src/model.rs` | The pack as data: protocols, nodes, answers, ranges, sources, facts. This is exactly what gets hashed and signed. |
| `src/pack.rs` | `Pack::new`: checks every rule and turns the data into a `Pack` the engine can trust. |
| `src/canonical.rs` | Canonical JSON: one exact byte string per pack, so a hash means "this content". |
| `src/session.rs` | `Intake`, `Event`, `Session`. A session is only a list of events. |
| `src/engine.rs` | The state machine that folds events into state. |
| `src/view.rs` | `View`: what the UI draws. |
| `src/error.rs` | `EngineError`: every way an event can be refused, each with a stable `code()`. |
| `src/lib.rs` | The three entry points: `start`, `apply`, `replay`. |

### A pack

A pack is a set of **protocols** (`primary_survey`, `hemorrhage`, ...). Each protocol is
a small graph of **nodes**:

- **question**: asks about one patient fact (`asks = "bleeding.severe"`), offers answers.
  Each answer says where to go next and may raise severity, add a red flag, or add tags
  that queue more protocols.
- **measure**: asks for a number (`asks = "breathing.rate"`). Ranges are checked in
  order; the first that matches decides where to go.
- **action**: an instruction ("press hard on the wound"). Goes to one next node. Lands
  in one of the old UI lists by its `bucket` (`immediate`, `assess`, `next`).
- **outcome**: the end of a protocol, with how urgently to evacuate.

Every node cites at least one source, carries `level` (who it is written for) and
`review` (`unreviewed` until a clinician signs it). The UI shows both.

### Why validation lives in the engine

`Pack::new` is the only way to get a `Pack`, and it refuses anything that breaks a rule.
The build tool (`tm-pack`) calls it, and so does every device when it loads a pack. A
pack that slipped past an old build tool still cannot reach a patient. It reports every
problem at once so an author fixes a file in one pass.

The rules (each has a test in `crates/tm-packs/tests/validation.rs`):

- every node has at least one `cite`, each to a source in `sources.toml`, with a locator
- every `next`, `entry` and `after_max` resolves to a node in the same protocol
- every node is reachable from the protocol's `entry`, and can reach an outcome
- every protocol has an outcome
- loops are only allowed through a `recheck = true` node with `max_visits` (1-50) and
  an `after_max` exit, and that exit has to actually leave the loop (see below)
- `level` and `review` on every node; ids are `a-z 0-9 _`, at most 64 long, unique per pack
- every question asks a known bool or enum fact; its answers are exactly the fact's
  values (`yes`/`no` for bool) plus `unsure`
- every measure asks a known number fact in the same unit; its last range has no
  bounds (so every number matches something); `min > max` and ranges after the
  catch-all are errors
- `unsure` goes where the worst answer goes, with at least the worst severity and at
  least the worst answer's tags (details below)
- a node only has the fields its kind uses (an outcome with a `next` is an error)
- `primary_survey` exists with priority 0; no other protocol uses priority 0
- fact keys, enum values, tags and source ids have their own character sets

### The unsure rule, exactly

The plan says `unsure` must route like the worst answer. "Worst" has to be decidable by
a program, so:

1. If exactly one answer is marked `worst = true`, that is the worst answer.
2. Otherwise the answer with the strictly highest `severity` is the worst.
3. Otherwise (a tie, or no severities at all) the pack is rejected: the author has to
   say which answer is worst.

Then `unsure` must have the same `next` as the worst answer, a severity at least as
high as any answer's, and every tag the worst answer adds. The same rule picks the
worst range on a measure, which is where `Skip` goes when someone cannot count.

### Sessions and events

A session is `{pack_hash, engine_version, events}` and nothing else. The events:

| JSON | Meaning |
|---|---|
| `{"type":"start","intake":{...}}` | first event, exactly once |
| `{"type":"answer","node":"q1","value":"yes"}` | answer the question on screen |
| `{"type":"measure","node":"m1","value":12}` | enter a number for the measure on screen |
| `{"type":"done","node":"a1"}` | did the action / acknowledged the outcome |
| `{"type":"skip","node":"x"}` | can't do it or don't know: `unsure` on a question, the worst range on a measure, move on for an action or outcome |

An event must name the node on screen. A late tap on a node that has already gone by
(`stale_node`), a node that is not in the pack (`unknown_node`), or an answer the
question does not offer (`unknown_answer`) is refused with an error, never a panic.

`apply(pack, session, event)` is literally "replay the session, then one more step".
So `replay` of the session `apply` returns always gives the same View that `apply`
returned. There is only one code path, so they cannot drift apart.

### Scheduling

On `start` the engine queues `primary_survey`, then every protocol whose `triggers`
match a tag. Tags come from the intake (see below), from `intake.tags` the UI sends,
and from answers' `add_tags`. Protocols run one at a time in order of `priority`, then
id. Each protocol runs at most once per session. A running protocol is not interrupted
when an answer queues a more urgent one; that one runs next (see open questions).

### Intake, and "unknown is never the fine case"

Intake fields are all optional. The engine turns them into tags the pack can trigger on:

| intake | tag |
|---|---|
| `conscious: false` | `intake:unresponsive` |
| `conscious: null` | `intake:responsive_unknown` |
| `breathing: false` | `intake:not_breathing` |
| `breathing: null` | `intake:breathing_unknown` |
| `obvious_bleeding: true` | `intake:bleeding` |
| `obvious_bleeding: null` | `intake:bleeding_unknown` |
| `age_band: "child"` etc. | `age:child` (`age:unknown` if missing) |

An unknown answer never produces the "fine" reading; it gets its own tag so the pack
decides what unknown means clinically, and the primary survey always runs first and
asks. The engine itself never skips a question because intake answered it.

`mechanism` (free text such as "fell off a ledge") is stored in the session and never
read by any decision. A test proves two sessions that differ only in mechanism produce
identical output.

### Severity, red flags, evacuation

Severity starts at `minor` and only rises (`minor < moderate < serious < critical`).
Red flags are added in the order they are first hit, never removed or repeated.
`evacuate` is the most urgent value of any outcome reached so far
(`none < self < soon < now`), and `null` until the first outcome. A property test walks
hundreds of random paths and checks none of these ever goes backwards.

### Recheck loops

"Press on the wound, then check: is it still bleeding?" is a loop. A loop is only
allowed through a node with `recheck = true`, `max_visits = N` and `after_max = "x"`.
The node can be entered N times; the N+1th time the engine goes to `after_max` instead
and records a `visit_limit` entry in the trail.

The validator proves every session ends. It takes the graph as it is once every visit
budget is spent (every edge into a recheck node replaced by an edge to its
`after_max`) and requires that graph to have no cycle. Then a session can only enter
recheck nodes finitely often, and between those it walks an acyclic graph. An
`after_max` that leads straight back into the loop is caught by this.

### Numbers

Measured values arrive as JSON numbers. The engine converts each to thousandths of
the unit (`12.5` -> `12500`, rounded half away from zero) and compares integers. Range
bounds in the pack are stored the same way (`min_milli`, `max_milli`), so no float is
ever compared or hashed. Bounds are inclusive at both ends; the first matching range
wins. NaN, infinity, and magnitudes over 10^12 are refused (`bad_measure`).

### The View

The View is a superset of the old Gemini JSON, so `TriageResult.tsx` keeps working:

```json
{
  "severity_level": "serious",
  "immediate_actions": ["..."], "assessment_steps": ["..."],
  "red_flags": ["..."], "next_steps": ["..."],
  "current": {
    "protocol": "hemorrhage", "protocol_title": "Severe bleeding",
    "node": "hem_check", "kind": "question", "text": "...",
    "answers": [{"value": "yes", "label": "Yes"}, ...],
    "unit": null, "evacuate": null,
    "level": "lay", "review": "unreviewed",
    "visit": 1, "max_visits": null,
    "cite": [{"source": "tccc-2024", "title": "...", "locator": "..."}]
  },
  "evacuate": "soon",
  "trail": [{"protocol": "...", "node": "...", "text": "...", "event": "answer", "value": "yes", "outcome": "Yes"}],
  "done": false,
  "pending_protocols": ["shock"],
  "pack_hash": "...", "engine_version": "0.1.0"
}
```

An action's text goes into its bucket's list when the action comes on screen; an
outcome's text goes into `next_steps`. A step visited twice in a loop is listed once.

### Determinism

Same pack + same events = the same View, byte for byte. How:

- no clock, randomness or I/O;
- every collection whose order can reach the output is a `Vec`, `BTreeMap` or
  `BTreeSet` (never a `HashMap`);
- no floats in the pack or the View (measured values are shown as decimal strings
  built from the integer thousandths);
- struct field order fixes JSON key order.

Tests check byte-identical View JSON across repeated runs, across `apply` versus
`replay`, and against a golden file (`crates/tm-packs/tests/fixtures/golden_view.json`;
regenerate deliberately with `UPDATE_GOLDEN=1 cargo test`).

### No panics

The library denies `unwrap`, `expect`, `panic!` and slice indexing outside tests
(clippy lints in `lib.rs`), so every bad input becomes an `EngineError`. A property test
throws random event streams (bad node ids, NaN, events in the wrong order) at it.

## Choices made where the plan was silent

- **`after_max`** is a new required field on recheck nodes: where to go when the
  visit budget is spent. The plan required `max_visits` but no exit.
- **`worst = true`** marker on an answer or range, for when severity alone does not
  single out the worst case.
- **Measure ranges** need a final catch-all range, so no measured number is left
  without a route.
- **`Event::Start { intake }`** is a struct variant so the JSON is
  `{"type":"start","intake":{...}}`; the other events are internally tagged too.
- **`skip`** on a question means `unsure`; on a measure, the worst range.
- **`review`** values are `unreviewed` and `reviewed`.
- **Engine version** is recorded in the session but replay does not refuse a session
  made by another engine version; the View reports the version that rendered it. The
  pack hash *is* enforced (`pack_mismatch`), because node ids only mean something in
  their own pack.
- Limits: 64 intake tags, 4096 bytes of mechanism, ids and tags at most 64 characters.

## Open questions

- **Preemption.** If a hemorrhage is discovered halfway through the fracture
  protocol, the engine finishes fracture first, then runs hemorrhage. Interrupting and
  resuming is possible but needs a clinical decision about what "resume" means.
- **Re-asking known facts.** If two protocols ask the same fact, both ask. Auto-filling
  from an earlier answer would break recheck questions, which must re-ask.
- **Red flags on `unsure`.** The validator does not require `unsure` to carry the worst
  answer's red flag (a red flag asserts something the person did not confirm). Pack
  authors decide per question.
