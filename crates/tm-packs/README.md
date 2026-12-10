# tm-packs

Turns the protocol files people write (`packs/*.toml`) into the one signed file the app
loads, and checks that file on the way back in.

```
packs/sources.toml  ─┐
packs/facts.toml    ─┼─ parse ─► PackData ─► Pack::new (validate) ─► canonical JSON ─► SHA-256 ─► Ed25519 ─► pack.json
packs/protocols/*.toml┘
```

## The `tm-pack` tool

```sh
cargo run -p tm-packs --bin tm-pack -- lint   packs                 # check, print every problem
cargo run -p tm-packs --bin tm-pack -- keygen --out signing.key     # new key pair
cargo run -p tm-packs --bin tm-pack -- build  packs --out pack.json --key signing.key
cargo run -p tm-packs --bin tm-pack -- verify pack.json --pubkey <64 hex>
```

- `lint` validates and writes nothing. Exit code 1 if anything is wrong, with every
  problem listed by file, protocol and node.
- `keygen` writes the secret seed (64 hex characters) to `--out` with permissions 0600
  and the public key to `--out.pub`. It prints the public key and key id, never the
  secret. It refuses to overwrite. `*.key` is in `.gitignore`; keep keys out of git.
  The real signing key belongs in the secrets manager, not on a laptop.
- `build` validates, compiles and signs. Building the same source with the same key
  always gives byte-identical output (Ed25519 signatures are deterministic), so anyone
  can rebuild and compare.
- `verify` runs the same checks the phone runs.

## Source format

Exactly as in `docs/REBUILD-PLAN.md`, plus the additions in the engine README
(`after_max`, `worst`, catch-all last range). One protocol per file, and the file name
must be the protocol id (`protocols/hemorrhage.toml` holds `id = "hemorrhage"`).
Unknown keys are errors with their path (`node[3].answer[1]: unknown field nxt`),
because a misspelled key silently ignored is a step silently changed.

Measure bounds are written in normal units (`max = 9`, `min = 35.5`) and stored as
integer thousandths (`max_milli = 9000`). More than three decimal places is an error,
not a rounding.

## Compiled pack

```json
{"hash":"<sha256 hex>","key_id":"<16 hex>","pack":{...},"sig":"<ed25519 hex>"}
```

### Canonical JSON

A hash only means "this content" if there is exactly one way to write the content as
bytes. The rules (`tm_engine::canonical`):

- object keys sorted, no whitespace;
- integers only; a float anywhere is an error (two programs can print one float two
  ways);
- absent optional fields, empty lists and `false` flags are left out.

The loader enforces this from both sides: it hashes the `pack` it received, and after
validating it re-serializes the content and requires the same hash. A file that encodes
the same pack differently (say with an explicit `"triggers": []`) is refused even if it
is correctly signed, so one pack can never have two hashes.

Protocols, sources and facts are sorted by id in the compiled pack, so the hash does
not depend on file order on disk. Order inside a protocol (nodes, answers, ranges) is
the author's and is kept: answers show in that order, and ranges are matched in it.

### Hash, signature, key id

- `hash` = SHA-256 of the canonical bytes of `pack`.
- `sig` = Ed25519 over `"trailmedic-pack-v1:" + the 32 raw hash bytes`. The prefix is
  domain separation: a signature made for a pack can never be passed off as a
  signature on anything else the same key signs.
- `key_id` = first 8 bytes of SHA-256(public key), hex. It only labels the key, so an
  error can say "signed by X, this build trusts Y". It is never used to choose which key
  to trust.

### Loading (`tm_packs::load(bytes, &trusted_key)`)

In order, each a distinct error: size (16 MiB max), JSON shape (exactly the four keys),
key id matches the trusted key, hash matches the content, signature verifies
(`verify_strict`, which rejects malleable signatures), content deserializes with no
unknown fields, the engine's full validation passes, and the content was canonical.
Only then is there a `Pack`.

Tests flip every single byte of a compiled pack one at a time and check that none of
them loads.

### `dev-unsigned`

The `dev-unsigned` feature adds `load_unsigned` (checks the hash, skips the signature)
and `compile_unsigned`. It exists for local experiments only. Without the feature
those functions do not exist at all, so a shipped build cannot call them by mistake.
Tests generate their own keys from fixed seeds and use the strict path.

## Features

| feature | default | what |
|---|---|---|
| `cli` | yes | the `tm-pack` binary and key generation (implies `source`) |
| `source` | via `cli` | reading TOML source directories |
| `dev-unsigned` | no | unsigned loading, tests and experiments only |

The WASM build uses no features: it only loads and verifies compiled packs, so the
TOML parser and key generation are not compiled into the app.

## Tests

`tests/fixtures/pack/` is a small pack with neutral text ("Fixture question A") and a
fixture source; no medical content, so these tests do not depend on the real packs.

| file | covers |
|---|---|
| `tests/validation.rs` | one test per validation rule, each breaking exactly that rule |
| `tests/source.rs` | TOML errors, unknown keys with paths, number conversion, file layout |
| `tests/signing.rs` | round trip, determinism, every-byte tamper, wrong key, forged key id, non-canonical, signed-but-invalid |
| `tests/engine.rs` | scheduling, severity, unsure, skip, ranges, recheck bound, errors, replay, golden View |
| `tests/props.rs` | property tests: monotonic severity/evacuation/red flags, replay = apply, determinism, termination, random junk events never panic |
