# tm-server

TrailMedic's backend. It does two jobs:

1. **Hands out protocol packs.** The phone downloads the signed, compiled pack
   (the medical content the engine runs) and keeps it for offline use.
2. **Backs up sessions and emergency contacts** for people who choose to make
   an account, so their history follows them to a new phone.

It does **not** make medical decisions. Its one model call, `POST /v1/explain`,
only puts the step the engine already chose into plainer words, and every answer
passes `tm-guard` first (see "Explain" below). Every triage decision is made on the phone by `tm-engine`, which works with no
signal. If this server is down, unreachable, or deleted, nobody's care changes:
the phone already has its pack and its engine.

## Why the server never decides with a model

The plan's first principle is "the engine decides; a model never does." A
model deciding on the server would break all three things that make TrailMedic safe:

- **No signal in the backcountry.** A decision that needs the server is a
  decision you can't get on a mountain. So decisions can't live here.
- **Determinism.** The engine gives the same output for the same pack and the
  same answers, byte for byte, and can be checked. A model can't.
- **Citations.** Every instruction comes from a pack node with a cited source.
  A model's sentence has no source.

The server's only "smart" step, replay (below), runs that same deterministic
engine to catch bugs. It never shows its result to the person as advice and
never overrides the phone.

## Routes

| Method | Path | Who | What |
|---|---|---|---|
| GET | `/health` | anyone | `200 {"status":"ok"}` or `503` if Postgres is unreachable |
| GET | `/v1/packs/latest` | anyone | which pack to run: `{hash, version, key_id, url}` |
| GET | `/v1/packs/{hash}` | anyone | the compiled signed pack file, cached forever |
| POST | `/v1/auth/register/start` | anyone | begin making an account (passkey) |
| POST | `/v1/auth/register/finish` | anyone | finish it; returns tokens |
| POST | `/v1/auth/login/start` | anyone | begin passkey sign-in |
| POST | `/v1/auth/login/finish` | anyone | finish it; returns tokens |
| POST | `/v1/auth/refresh` | refresh token | new access + refresh token |
| POST | `/v1/auth/logout` | signed in | sign this device out |
| POST | `/v1/auth/logout-all` | signed in | sign every device out (lost phone) |
| GET | `/v1/account` | signed in | account id, passkeys, signed-in device count |
| DELETE | `/v1/account` | signed in | delete the account and everything under it |
| POST | `/v1/account/passkeys/start` / `finish` | signed in | add another passkey (second phone, hardware key) |
| PUT | `/v1/sessions/{uuid}` | signed in | upload/replace one engine session |
| GET | `/v1/sessions?since=&limit=` | signed in | everything changed after a cursor |
| DELETE | `/v1/sessions/{uuid}` | signed in | delete one session |
| PUT | `/v1/contacts/{uuid}` | signed in | upload/replace one emergency contact |
| GET | `/v1/contacts?since=&limit=` | signed in | contacts changed after a cursor |
| DELETE | `/v1/contacts/{uuid}` | signed in | delete one contact |
| POST | `/v1/explain` | signed in | plain-language answer about the current step (see Explain) |

"Signed in" means an `Authorization: Bearer <access token>` header. Nothing
medical needs an account: someone who never signs up never talks to anything
here except the two pack routes.

Chat (`chat_messages` in the old Supabase schema) is not carried over; it is
being removed from the app. The old `emergency_assessments` table maps to
`sessions` (the event log replaces the stored Gemini answer). The old
`profiles.email` has no equivalent: there is no email anywhere.

## Packs

`TM_PACKS_DIR` holds files the pack build produced:

```
latest.json      {"hash": "<64 hex>", "version": "2026.12.0"}
<64 hex>.json    {"pack": {...}, "hash": "<64 hex>", "sig": "<hex>", "key_id": "<hex>"}
```

The pack hash is SHA-256 over the canonical JSON of `pack` (keys sorted, no
whitespace). Before serving a pack, or handing it to replay, the server
recomputes that hash and requires it to match both the file name and the
`hash` inside. A file that doesn't match is refused (500 and an error log),
never served. The hash in the URL must be exactly 64 lowercase hex characters,
so the URL can't be used to read other files.

The Ed25519 signature is checked on the phone, by the engine, because the
phone is the party that must not trust the network (or this server).

Because a pack file is named by its own hash, its content can never change, so
`/v1/packs/{hash}` is sent with `Cache-Control: public, max-age=31536000,
immutable`. `latest` is `no-cache` with an ETag, so the phone can ask "still
the same?" cheaply. Publishing a new pack = copy the new `<hash>.json` in, then
replace `latest.json`. No restart.

## Accounts and sign-in (passkeys)

**No passwords, no email, no username.** An account is a random UUID plus one
or more passkeys.

A passkey is a key pair made by the phone's own passkey manager (iCloud
Keychain, Google Password Manager, a hardware key). The private half never
leaves the device; the server stores only the public half. Signing in = the
phone signs a random challenge from the server after Face ID / fingerprint /
PIN, and the server checks the signature. The `webauthn-rs` library does every
cryptographic check (signature, origin, relying-party id, user verification,
signature counter).

**Register:**
1. App calls `register/start` (optional `{"label": "Trail phone"}`, a name only
   the person's passkey manager sees; the server doesn't store it).
2. Server makes a new account id and a challenge, stores the ceremony state for
   5 minutes, returns `{ceremony_id, options}`.
3. App passes `options` to `navigator.credentials.create()`.
4. App sends the result to `register/finish` with the `ceremony_id`.
5. Server verifies it, creates the account and its data key, stores the public
   key, and returns tokens. Nothing about the account exists until this step.

**Sign in:** same shape with `login/start` / `navigator.credentials.get()` /
`login/finish`. It's "discoverable": the passkey itself says which account it
belongs to, so the person never types anything.

Each ceremony can be finished **once**. A failed attempt still uses up its
challenge.

### Tokens

- **Access token**: lives 15 minutes. Format `v1.<payload>.<signature>`; the
  payload names the account and the device's auth session, the signature is
  HMAC-SHA256 with a key derived from `TM_MASTER_KEY`. On every request the
  server also checks that the device's auth session hasn't been revoked, so
  sign-out works instantly, not in 15 minutes.
- **Refresh token**: random 32 bytes, lives 30 days from last use. The server
  stores only its SHA-256. Each refresh returns a **new** refresh token and
  retires the old one. If a retired refresh token ever shows up again, someone
  copied it, so the server revokes that whole device session.

**For the app:** make refresh single-flight (one refresh at a time per
device). Two tabs refreshing with the same token at once will look like
theft and sign that device out.

## Encryption at rest

Everything medical, every location, and every contact detail is stored
encrypted. Plain columns are only ids, revision numbers, timestamps, the pack
hash and the engine version string.

Envelope encryption, step by step:

1. `TM_MASTER_KEY` (32 random bytes, in the environment, never in the
   database) is never used directly. HKDF derives two separate keys from it:
   the **key-encryption key** and the **token-signing key**.
2. Each account gets its own random 32-byte **data key** when it's created.
   The database stores it only encrypted ("wrapped") by the key-encryption
   key, tied to that account id.
3. From the data key, HKDF derives a field-encryption key and a MAC key.
4. Each stored field (event log, phone's View, server's View, location,
   contact) is sealed with AES-256-GCM, a fresh random nonce each time, and
   "associated data" naming the table, account, row and field. Ciphertext
   copied into another row, field or account fails to decrypt instead of
   showing someone else's data (a test proves this).

What this protects against: a stolen database dump or backup is unreadable
without `TM_MASTER_KEY`. What it does not protect against: someone who
controls the running server (it holds the master key to answer sync requests).
This is encryption at rest, not end-to-end encryption; end-to-end would stop
the server from replaying sessions to catch engine bugs.

**Lose `TM_MASTER_KEY` and every stored session and contact is gone for good.**
Keep it in Railway variables / Infisical and back it up offline. Rotating it is
possible later (`accounts.kek_version` exists for that) but not built.

### Logs

Logs are JSON lines with method, the **route template** (`/v1/sessions/{id}`,
never the real id), status and latency. They never contain request or response
bodies, query strings, headers, tokens, locations or engine error messages. The
startup config line redacts the database URL and master key. An engine
divergence logs the pack hash and the *names* of differing fields only.

## Sync

The phone is the source of truth and works offline; the server is a backup
and a way to move data between the person's own devices.

- The **phone makes the UUID** for each session and contact.
- Each record carries a **revision** the phone increases on every change.
- The server's rule ("last write wins, by revision"):

| Server has | Phone sends | Result |
|---|---|---|
| nothing | any revision ≥ 1 | stored |
| revision N | revision > N | stored (replaces) |
| revision N, same body | revision N | `200 unchanged` (safe retry) |
| revision N, different body | revision N | `409 conflict` (client bug or two devices racing) |
| revision N | revision < N | `409 stale` + `server_revision`; pull first |
| deleted | anything | `410 gone`; deleted ids are never reused |

"Same body" is checked with a keyed fingerprint (HMAC under the account's MAC
key), so the server can spot a retry without decrypting and without storing a
plain hash of medical data.

**Deletes** keep a tombstone: the row stays with no data (the encrypted fields
are set to NULL, not hidden) so other devices learn "this was deleted."
Deleting an id the server never saw still records the tombstone, so delete
always wins.

**Cursor.** Every write takes the next number from one Postgres sequence.
`GET ?since=<cursor>` returns rows with a bigger number, oldest first, plus the
cursor to send next time and `has_more`. Writes for one account are serialized
(row lock on the account), so numbers are handed out in commit order and a
device can't miss a change.

**Isolation.** Every query includes the caller's account id, and the primary
key is `(account_id, id)`. Two accounts using the same UUID get two separate
rows; one can't read, overwrite, delete or even detect the other's. Tests
prove this for sessions and contacts.

### Session upload body

```json
{
  "revision": 3,
  "session": { "pack_hash": "<64 hex>", "engine_version": "0.1.0", "events": [ ... ] },
  "view": { "severity_level": "critical", "...": "the View (or part of it) the phone showed" },
  "location": { "lat": 0, "lon": 0, "accuracy_m": 0 }
}
```

`location` is optional. Unknown top-level fields are rejected (422) so a
client bug can't silently drop data.

## Replay and engine divergence

On every session upload the server re-runs the engine (`Replayer` trait in
`src/replay.rs`) on the same pack and event log and compares the result with
the `view` the phone sent. Every field the phone sent must match exactly.

- match: `replay.status = "match"`
- mismatch: stored anyway, plus one `engine_divergences` row with the session
  id, pack hash, both engine versions and the **names** of the differing
  fields (no values). That table is a bug list: a stale app build, a pack
  mismatch, or a real engine defect.
- engine refuses the session: `engine_error`, also recorded as a divergence
  (the engine's message is dropped; it may quote answers).
- pack not on this server: `pack_unavailable`, nothing recorded.
- no engine wired in yet: `engine_unavailable` (that's today; see below).

Replay never blocks a sync and never changes what the person sees.

## Explain

`POST /v1/explain` with `{"session": <engine Session>, "question": "..."}`
(question 1 to 500 characters; no other fields, so a client cannot send a View).

1. The server replays the session with `EngineReplayer` (signature-checked
   pack) to get the View. Nothing the client says about the View is used.
2. It builds the prompt with `tm_guard::prompt` from that View, the pack's own
   step text and the question. System prompt: `prompts/explain.md`.
3. It calls the Anthropic Messages API (`claude-sonnet-5-5`, structured JSON
   output, `fallbacks: "default"`), 12 s timeout, behind the `ModelClient`
   trait so tests use a scripted model.
4. It runs `tm_guard::check` against the same View and returns
   `{"accepted": true, "answer": {...}}` or `{"accepted": false}`.

| Status | Body | When |
|---|---|---|
| 200 | `{"accepted": true, "answer": ...}` | answer passed the guard |
| 200 | `{"accepted": false}` | guard rejected it, or the model refused / ran out of tokens |
| 400 | `bad_request` | bad question, malformed session, unknown pack, session doesn't replay |
| 401 | `unauthorized` | no or bad access token |
| 429 | | over the explain rate limit |
| 502 | `explain_failed` | the API failed or timed out |
| 503 | `explain_unavailable` | no `ANTHROPIC_API_KEY`, or no `TM_PACK_PUBKEY` (no replay) |

Rejected text is never returned, stored or logged. The log line holds the
prompt version, model id, accepted or not, and reason codes only.

**What goes to Anthropic:** the system prompt; the current step's text, kind,
answer labels and the fact it asks about; the trail (each step's text and
result); severity, evacuation call and red flags; and the question. Not sent:
the account id, tokens, location, contacts, the intake's mechanism text, or
anything else stored for the account. The app must ask the person before it
sends a question (see the plan's Privacy note).

## Protection

- **Rate limits** per client IP (token bucket): all routes 20/s with bursts of
  120 (a phone coming back into signal uploads its backlog at once); sign-in
  and account routes one every 2 s with bursts of 10; `/v1/explain` one every
  3 s with bursts of 10 on top of that (each call costs a model request).
  IPv6 is grouped by /64.
  Behind a proxy, set `TM_TRUSTED_PROXY_HOPS`; the client IP is then read from
  the right end of `X-Forwarded-For` (the left end is whatever the client
  claimed).
- **CORS**: only the origins in `TM_CORS_ORIGINS` (default: `TM_RP_ORIGIN`). No
  wildcard, no cookies.
- **Security headers**: HSTS, `nosniff`, `X-Frame-Options: DENY`, a deny-all
  CSP, `Referrer-Policy: no-referrer`, `Cache-Control: no-store` on API
  responses.
- **Size and time limits**: 512 KiB request bodies, 15 s per request, 16 MiB
  per pack file.

## Configuration

Environment only. See `.env.example`.

| Variable | Required | Meaning |
|---|---|---|
| `TM_DATABASE_URL` | yes | Postgres URL |
| `TM_MASTER_KEY` | yes | base64 of 32 random bytes (`openssl rand -base64 32`) |
| `TM_PACKS_DIR` | yes | folder with `latest.json` and `<hash>.json` |
| `TM_RP_ID` | yes | passkey domain, e.g. `trailmedic.org` |
| `TM_RP_ORIGIN` | yes | app origin, e.g. `https://trailmedic.org` (https, or http://localhost) |
| `TM_BIND` | no | listen address; default `0.0.0.0:$PORT` or `0.0.0.0:8080` |
| `TM_CORS_ORIGINS` | no | comma list of allowed browser origins |
| `TM_TRUSTED_PROXY_HOPS` | no | proxies in front that append `X-Forwarded-For` (Railway: 1) |
| `TM_LOG` | no | log filter, default `info,sqlx=warn,tower_http=warn` |
| `ANTHROPIC_API_KEY` | no | turns on `/v1/explain`; without it that route answers 503 |

Passkeys are bound to `TM_RP_ID` forever. Changing it later strands every
existing passkey, so pick the final domain before launch. If the API lives on
`api.trailmedic.org` and the app on `trailmedic.org`, `TM_RP_ID` is
`trailmedic.org` and `TM_RP_ORIGIN` is `https://trailmedic.org`.

Migrations are compiled into the binary and run at startup.

## Running and testing

```sh
# unit tests + HTTP tests that need no database
cargo test -p tm-server

# full suite: a Postgres role that may CREATE DATABASE; each test makes and drops its own DB
TM_TEST_DATABASE_URL=postgres://user:pass@127.0.0.1:5432/postgres cargo test -p tm-server
```

Without `TM_TEST_DATABASE_URL`, database tests print `SKIPPED ...` and pass, so
CI without Postgres stays green. CI should add a Postgres service and set that
variable so the database tests actually run.

The passkey test uses a software authenticator that makes real signatures. It
can't store discoverable keys or return a user handle, so the test fills in
those two things the way a phone's passkey manager would.

## Container

```sh
docker build -f crates/tm-server/Dockerfile -t tm-server .   # from the repo root
```

Multi-stage: compiled in `rust:1.89-bookworm`, run in
`gcr.io/distroless/cc-debian12` as a non-root user with no shell. TLS is
rustls, so no OpenSSL. Packs go in `/srv/packs` (mount a volume or copy them in
a later build stage). For Railway: `RAILWAY_DOCKERFILE_PATH=crates/tm-server/Dockerfile`,
build context = repo root, add a Postgres service, set the variables above,
health check path `/health`.

## Files

```
src/main.rs          start-up: config, Postgres, migrations, serve, graceful shutdown
src/lib.rs           AppState, module list
src/config.rs        env parsing, secret redaction
src/http.rs          routes, CORS, headers, limits, rate limiting, client IP
src/packs.rs         pack store, hash check, pack routes
src/auth/passkey.rs  WebAuthn ceremonies
src/auth/token.rs    access token format
src/auth/mod.rs      auth extractor, refresh rotation, sign-out, account info/delete
src/crypto.rs        envelope encryption
src/canonical.rs     canonical JSON
src/sync.rs          sessions and contacts sync, revision rule, tombstones
src/replay.rs        Replayer trait, stub, View comparison
src/explain.rs       /v1/explain, ModelClient trait, Anthropic client
migrations/          SQL schema
tests/               HTTP tests (tests/common = harness)
```

## Deviations from the plan, and known gaps

Written down rather than over-built:

- **`rust-version = "1.89"`** for this crate instead of the workspace's 1.85,
  because webauthn-rs 0.6 needs 1.89.
- **Packs dir layout** (`latest.json` + `<hash>.json`) is defined here; the
  plan names the manifest fields but not the files. The pack build must write
  that layout (or the integrator adapts `packs.rs`).
- **Pack signatures are not verified on the server**, only the hash. The
  engine on the phone verifies the signature. Adding server-side verification
  needs the public key list and the `key_id` definition from tm-packs.
- **View comparison is "every field the phone sent must match"**, because the
  plan says the phone uploads a View *summary*.
- **`delete` of an unknown id stores a tombstone** so delete always wins.
- **Divergence rows are kept when a session is deleted** (they hold only field
  names and versions); they go when the account is deleted.
- **Tombstones are never purged.** They hold no data; a cleanup job can come later.
- **Master-key rotation** is not built (`kek_version` is there for it).
- **Account deletion uses the normal 15-minute access token**, not a fresh
  passkey check.
- **Concurrent refresh from one device** counts as reuse (see Tokens).
