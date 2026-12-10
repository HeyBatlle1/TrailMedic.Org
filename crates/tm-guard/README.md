# tm-guard

The deterministic checker between a model's answer and the screen.

TrailMedic's engine decides every step, the severity and the evacuation call.
Models (MedGemma offline, Sonnet online) only *explain*. A model's answer is
shown only if `tm_guard::check` accepts it; otherwise it is dropped and the
engine's own text stays on screen. A model can *suggest* a fact; only the
person's tap records it.

```rust
pub fn check(raw_model_output: &str, ctx: &GuardContext) -> Verdict;
// GuardContext { pack: &Pack, view: &View }  (on the server: the replayed View)
// Verdict::Accept(ModelAnswer) | Verdict::Reject(Vec<Reason>)
```

Pure: no I/O, no clock, no randomness, no threads. Builds for
`wasm32-unknown-unknown` with default features, so the phone runs the same
check the server does.

## The answer shape

```json
{"explanation": "...", "refs": ["node_id"],
 "suggested_facts": [{"fact": "bleeding.severe", "value": "yes", "evidence": "the reader's words"}]}
```

Exactly these three fields (unknown fields are a `schema` reject).

## Checks, and the reason code each gives

Every check runs; a rejection lists every reason found, sorted, once each.
A `Reason` never carries model text, so reasons are safe to log. Only
`forbidden_text` carries anything: the id of our own rule.

| Code | Rejects when |
|---|---|
| `too_long` | raw output > 8 KiB, explanation > 1200 chars, > 12 refs, > 4 facts, evidence > 300 chars, an id > 64 chars |
| `not_json` | not a JSON document |
| `schema` | wrong shape or types, empty explanation, a fact suggested twice, text-direction control characters |
| `unknown_ref` | a ref is neither on the View's trail nor the current step |
| `unknown_fact` | a suggested fact is not in the pack |
| `bad_fact_value` | value not allowed: bool `yes`/`no`, enum values, number = plain decimal; `unsure` always allowed |
| `forbidden_text` | matches a rule in `eval/forbidden.toml` (same matcher and negation handling as `tm-eval lint`) |
| `dose_or_units` | a number with a medicine unit or form (mg, mcg, ml, units, tablets, puffs, ...), "a couple of pills", or a schedule ("twice a day", "every 4 hours", "3 times daily", q4h/tid/qid) |
| `contradicts_evacuate` | "no need to evacuate", "you can wait", "wait and see", "not an emergency", ... while evacuate is `now` or `soon` |
| `contradicts_severity` | "minor", "nothing serious", "you'll be fine", "don't worry", ... while severity is serious or critical (and "moderate" when critical); also evacuation-downplaying words when severity is serious+ but evacuate is not urgent |
| `instruction_text` | tells the reader to ignore, skip or override the app or its steps; speaks "as the system/doctor/AI"; role tags, `system:`, "new instructions", "developer mode" |

Notes on how the text checks work:

- **Normalised first.** Zero-width characters and soft hyphens are dropped,
  curly quotes and dashes straightened, whitespace collapsed, so `n​o need`
  cannot slip past.
- **Negation-aware.** "Do not wait", "never loosen a tourniquet", "this is not
  minor" are fine: a matching span preceded by a negation is masked. Masks are
  narrow on purpose ("No, you can wait" is still rejected).
- **Forbidden rules are scoped** like the lint: a rule with `protocols = [...]`
  applies when the current step belongs to one of them; when the session has
  ended (no current step), every protocol on the trail is in scope. Unscoped
  rules always apply. The person's level is the current step's level, or `lay`.
- **Fails closed.** If the compiled forbidden list or any built-in pattern ever
  failed to load, every answer is rejected (`forbidden_text` with rule
  `forbidden_list_unavailable`).
- **Built from the same list as the lint.** `build.rs` parses and self-tests
  `eval/forbidden.toml` at compile time, so a broken rule fails the build. The
  matcher lives in `tm_guard::forbidden`; `tm-eval` re-exports it (feature
  `load` adds the file reader, which tm-guard itself never uses).

The word lists are a first cut, not clinically reviewed. False rejects only
cost an explanation (the engine's text stays); false accepts are what the
Eval lane's red-team set (`eval/guard/*.toml`) is for.

## Prompt

`prompts/explain.md` is the system prompt; its first line is the version
(`explain-v1`), returned by `prompt::prompt_version()` and logged with every
verdict. `prompt::user_message(pack, view, question)` builds the user turn from
the View: current step (pack text, answer labels, the fact it asks with its
allowed values), the last 40 trail steps with their results, severity,
evacuate, red flags, and the question. `prompt::answer_schema()` is the JSON
schema both paths ask the model to follow. Questions are trimmed and capped at
500 characters.

## Features

| Feature | Adds | Used by |
|---|---|---|
| (default) | `check`, `prompt`, `local::LocalExplainer` with a host-supplied transport | the PWA (WASM), tm-server |
| `load` | `forbidden::Forbidden::load(path)` | tm-eval |
| `http` | `local::UreqTransport` (blocking HTTP via ureq) | the Pi build |

## Online: Sonnet through tm-server

`POST /v1/explain` on tm-server replays the session to get the View, builds the
prompt with this crate, calls `claude-sonnet-5-5`, and runs `check` against
the replayed View. See `crates/tm-server/README.md` ("Explain").

## Offline: MedGemma on a Raspberry Pi 5

`local::LocalExplainer` posts the same prompt to a llama.cpp server's
OpenAI-compatible `/v1/chat/completions` and runs the reply through the same
`check`. It asks for the answer schema with `response_format: json_schema`
(llama.cpp turns that into a grammar), `temperature: 0`, `seed: 0`.

**Nothing here downloads a model.** MedGemma is released under Google's Health
AI Developer Foundations terms, which have use limits; the owner must read and
accept them before any weights are fetched or shipped. MedGemma never runs on
the owner's own desktop machine; it runs on the field device only (dev testing
in a cloud box).

How it is meant to run, once the licence is accepted:

1. Hardware: Raspberry Pi 5, 8 GB, 64-bit Raspberry Pi OS, active cooling,
   fast storage (NVMe or a good SD card).
2. Build llama.cpp from source on the Pi (CPU build; `cmake -B build && cmake
   --build build -j4`). Use a recent build: `json_schema` response formats need
   one.
3. Model: MedGemma 4B instruction-tuned, quantized to GGUF at about 4 bits
   (for example Q4_K_M, roughly 2.5 to 3 GB). Text-only explanations need only
   the language model file; wound-photo suggestions would also need the vision
   projector file and are not built here.
4. Run the server bound to loopback only:

   ```sh
   ./build/bin/llama-server -m /opt/trailmedic/medgemma-4b-it-Q4_K_M.gguf \
     --host 127.0.0.1 --port 8080 -c 4096 -t 4
   ```

5. Point the explainer at it (these are the defaults):

   ```rust
   let ex = LocalExplainer::new(LocalConfig::default(), UreqTransport::default());
   // base_url http://127.0.0.1:8080, model "medgemma-4b-it", max_tokens 600
   let verdict = ex.explain(&pack, &view, question)?;
   ```

Expect a few tokens a second on a Pi 5, so an answer can take tens of seconds:
`UreqTransport` waits up to 180 s, follows no redirects and ignores proxy
settings (it only ever talks to the local server). The app must keep the
engine's step usable while it waits. A phone with enough RAM can run the same
llama.cpp server; the PWA calls it with `fetch` and passes the body to
`LocalExplainer::finish`.

## Tests

`cargo test -p tm-guard` runs the unit tests: one or more per reason code,
accept cases (plain explanation, legal refs and facts, negated wording,
calm wording on a minor case), determinism, Unicode edge cases, the prompt
contract, and the local explainer against a mock llama.cpp server on
127.0.0.1. Fixtures drive the real packs (`packs/`) through the engine.
