# tm-wasm

The engine, compiled to WebAssembly, for the TrailMedic PWA. This is how the app runs
protocols on the phone with no signal: the pack file and this module are cached by the
service worker, and every decision happens in the browser. Nothing here talks to a
network.

It is a thin wrapper. All logic is in `tm-engine` (decisions) and `tm-packs`
(signature check). This crate only turns JSON strings into Rust types and back, and
turns errors into something JavaScript can read.

## Build

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked   # must match Cargo.lock
crates/tm-wasm/build.sh
```

That writes an ES module package to `crates/tm-wasm/pkg/` (gitignored):
`tm_wasm.js`, `tm_wasm.d.ts`, `tm_wasm_bg.wasm`, `package.json` (name `tm-wasm`).
The script refuses to run if the installed `wasm-bindgen` does not match the version in
`Cargo.lock`, because a mismatch produces glue code that fails at runtime. It strips the
symbol-name section (via `CARGO_PROFILE_RELEASE_STRIP`, so the shared root profile is
untouched) and runs `wasm-opt -Os` if binaryen is installed.

Size today: about 465 KB of wasm, about 145 KB gzipped (without wasm-opt). Most of that
is JSON (de)serialization and Ed25519 verification.

`FEATURES=dev-unsigned crates/tm-wasm/build.sh` adds `TrailMedicEngine.loadUnsigned`
for local experiments. Never ship that build.

Check the package in Node:

```sh
node crates/tm-wasm/examples/smoke.mjs <compiled-pack.json> <public-key-hex>
```

## JavaScript API

```ts
import init, { TrailMedicEngine, engineVersion } from "tm-wasm";

await init();                                   // fetches tm_wasm_bg.wasm (Vite resolves the URL)

const packBytes = new Uint8Array(await (await fetch("/packs/current.json")).arrayBuffer());
const PACK_PUBKEY = "…64 hex chars…";            // baked into the app at build time
const engine = new TrailMedicEngine(packBytes, PACK_PUBKEY);   // throws if not signed by that key

// 1. Start: intake in, {session, view} out.
let { session, view } = JSON.parse(engine.start(JSON.stringify({
  conscious: true,           // true | false | null (unknown)
  breathing: null,
  obvious_bleeding: true,
  age_band: "adult",         // infant | child | adult | older_adult | null
  tags: ["injury:bleeding"],
  mechanism: "fell about 3 m onto rocks",   // stored, never used for decisions
})));

// 2. Each tap is one event.
const step = view.current;   // {node, kind, text, answers, unit, cite, level, review, ...}
const event =
  step.kind === "question" ? { type: "answer",  node: step.node, value: "yes" } :
  step.kind === "measure"  ? { type: "measure", node: step.node, value: 14 } :
                             { type: "done",    node: step.node };
// "I don't know / can't do it":  { type: "skip", node: step.node }

({ session, view } = JSON.parse(engine.apply(JSON.stringify(session), JSON.stringify(event))));

// 3. Persist only `session` (the event log). Rebuild the screen any time:
view = JSON.parse(engine.replay(JSON.stringify(session)));

engine.packHash;      // hex hash of the loaded pack (also in session.pack_hash)
engineVersion();      // "0.1.0"
engine.free();        // optional: release wasm memory when done with this pack
```

| Method | In | Out |
|---|---|---|
| `new TrailMedicEngine(bytes, pubkeyHex)` | compiled pack bytes, trusted Ed25519 public key (64 hex) | engine, or throws |
| `start(intakeJson)` | `Intake` JSON | `{"session": Session, "view": View}` JSON |
| `apply(sessionJson, eventJson)` | `Session` JSON, `Event` JSON | `{"session": Session, "view": View}` JSON |
| `replay(sessionJson)` | `Session` JSON | `View` JSON |
| `packHash` (getter) | | hex string |
| `engineVersion()` | | version string |

The shapes of `Intake`, `Event`, `Session` and `View` are documented in
`crates/tm-engine/README.md`. `view` keeps the old Gemini fields
(`severity_level, immediate_actions, assessment_steps, red_flags, next_steps`), so
`TriageResult.tsx` can render it unchanged while the step-by-step UI is built on
`view.current`.

### Errors

Every method throws a JS `Error` whose `message` is JSON:

```js
try {
  engine.apply(sessionJson, eventJson);
} catch (e) {
  const { code, message } = JSON.parse(e.message);
  // code is stable; message is for logs and humans
}
```

| code | meaning | what the UI should do |
|---|---|---|
| `stale_node` | the event names a step that is no longer on screen (double tap, old tab) | ignore it and re-render the current view |
| `unknown_node`, `unknown_answer`, `wrong_event` | the UI sent something the step does not offer | bug in the UI; log it |
| `bad_measure` | the number is NaN, infinite, or absurdly large | ask again |
| `not_started`, `already_started`, `finished` | event order is wrong | bug in the UI |
| `pack_mismatch` | the saved session was recorded with a different pack | keep the session read-only; load the pack with that hash to replay it |
| `bad_json`, `input_too_large`, `bad_intake` | the JSON in was not valid | bug in the UI |
| `pack_bad_signature`, `pack_hash_mismatch`, `pack_key_mismatch`, `pack_not_canonical`, `pack_malformed`, `pack_invalid`, `pack_too_large`, `bad_key` | the pack file must not be used | keep using the last good cached pack |
| `internal` | engine bug | report the session JSON |

A rejected event changes nothing: keep the old `session` and carry on.

## Why it is built this way

- **JSON strings in and out**, not JS objects through `serde-wasm-bindgen`: the
  session JSON is exactly what gets stored and synced, the same bytes the server
  replays. One serialization path means the server's replay and the phone's cannot
  disagree because of a conversion layer.
- **The public key is passed in, not read from the pack.** The pack carries a `key_id`
  only so errors can say which key signed it. Trusting a key the file names would make
  the signature meaningless.
- **No `dev-unsigned` by default.** The only way to load a pack in a normal build is
  with a valid signature from the key the app trusts.
- **No panics.** A panic in wasm kills the module. The engine and loader deny
  `unwrap`/`expect`/`panic!`/indexing in library code, and property tests throw random
  events and corrupted pack bytes at them.
- `src/api.rs` holds the real functions as plain Rust so they are tested with
  `cargo test` (`tests/api.rs`); `src/lib.rs` is only the wasm-bindgen wrapper.
