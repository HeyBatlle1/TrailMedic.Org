#!/usr/bin/env bash
# Build what the app needs from the Rust side, before Vite runs:
#
#   1. the engine as WebAssembly (crates/tm-wasm/build.sh), copied to src/engine/wasm/
#   2. the signed protocol pack, published into public/packs/ (latest.json + <hash>.json)
#   3. .tm-build/pack.pubkey: the public key the app is built to trust
#
# Which key signs the pack:
#
#   TM_PACK_SIGNING_KEY_FILE=/path/to/secret.key  and  VITE_TM_PACK_PUBKEY=<64 hex>
#       The real key (release builds). The built pack is verified against
#       VITE_TM_PACK_PUBKEY, so a key/pubkey mismatch fails the build here instead of
#       shipping an app that refuses its own pack.
#
#   neither set
#       A throwaway key is made under /tmp for this build and deleted afterwards. The
#       app trusts that key only. Fine for local dev and CI; never for a release.
#       TM_RELEASE=1 (or Netlify's CONTEXT=production) refuses this.
#
# Needs: cargo, the wasm32-unknown-unknown target, wasm-bindgen-cli at the version in
# Cargo.lock. TM_INSTALL_TOOLS=1 installs the last two if missing.
# TM_SKIP_WASM_BUILD=1 reuses an existing crates/tm-wasm/pkg (faster dev loops).
#
# Secrets: the secret key is never printed and never written inside the repo.
set -euo pipefail

APP="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ROOT="$(cd "$APP/.." && pwd)"
PKG="$ROOT/crates/tm-wasm/pkg"
OUT_WASM="$APP/src/engine/wasm"
OUT_PACKS="$APP/public/packs"
OUT_BUILD="$APP/.tm-build"

say() { echo "[prepare-engine] $*"; }
die() { echo "[prepare-engine] error: $*" >&2; exit 1; }

command -v cargo >/dev/null 2>&1 || die "cargo not found. Install Rust (https://rustup.rs) first."

release=0
if [ "${TM_RELEASE:-}" = "1" ] || [ "${CONTEXT:-}" = "production" ]; then release=1; fi

# ---- 1. engine (wasm) --------------------------------------------------------------
WB_VERSION="$(grep -A1 '^name = "wasm-bindgen"$' "$ROOT/Cargo.lock" | sed -n 's/^version = "\(.*\)"$/\1/p')"
if [ "${TM_INSTALL_TOOLS:-}" = "1" ]; then
  rustup target add wasm32-unknown-unknown >/dev/null
  if [ "$(wasm-bindgen --version 2>/dev/null | awk '{print $2}' || true)" != "$WB_VERSION" ]; then
    say "installing wasm-bindgen-cli $WB_VERSION"
    cargo install wasm-bindgen-cli --version "$WB_VERSION" --locked
  fi
fi

if [ "${TM_SKIP_WASM_BUILD:-}" = "1" ] && [ -f "$PKG/tm_wasm_bg.wasm" ]; then
  say "reusing $PKG (TM_SKIP_WASM_BUILD=1)"
else
  "$ROOT/crates/tm-wasm/build.sh" >/dev/null
fi
rm -rf "$OUT_WASM"
mkdir -p "$OUT_WASM"
cp "$PKG/tm_wasm.js" "$PKG/tm_wasm.d.ts" "$PKG/tm_wasm_bg.wasm" "$PKG/tm_wasm_bg.wasm.d.ts" "$OUT_WASM/"
say "engine: $(wc -c < "$OUT_WASM/tm_wasm_bg.wasm") bytes wasm ($(gzip -9c "$OUT_WASM/tm_wasm_bg.wasm" | wc -c) gzipped)"

# ---- 2. pack -------------------------------------------------------------------------
tm_pack() { (cd "$ROOT" && cargo run -q -p tm-packs --bin tm-pack -- "$@"); }

tmp="$(mktemp -d /tmp/tm-pack-build.XXXXXX)"
trap 'rm -rf "$tmp"' EXIT

if [ -n "${TM_PACK_SIGNING_KEY_FILE:-}" ]; then
  [ -f "$TM_PACK_SIGNING_KEY_FILE" ] || die "TM_PACK_SIGNING_KEY_FILE does not point to a file"
  [ -n "${VITE_TM_PACK_PUBKEY:-}" ] || die "TM_PACK_SIGNING_KEY_FILE is set but VITE_TM_PACK_PUBKEY is not"
  key="$TM_PACK_SIGNING_KEY_FILE"
  pubkey="$VITE_TM_PACK_PUBKEY"
  say "pack: signing with TM_PACK_SIGNING_KEY_FILE"
else
  [ "$release" = "0" ] || die "release build without TM_PACK_SIGNING_KEY_FILE. Refusing to ship a pack signed by a throwaway key."
  [ -z "${VITE_TM_PACK_PUBKEY:-}" ] || die "VITE_TM_PACK_PUBKEY is set but TM_PACK_SIGNING_KEY_FILE is not; set both or neither"
  key="$tmp/dev.key"
  tm_pack keygen --out "$key" >/dev/null
  pubkey="$(tr -d '[:space:]' < "$key.pub")"
  say "pack: signing with a THROWAWAY key (dev/CI only). The app built now trusts only that key."
fi

echo "$pubkey" | grep -Eq '^[0-9a-f]{64}$' || die "the pack public key must be 64 lowercase hex characters"

rm -rf "$OUT_PACKS"
mkdir -p "$OUT_PACKS"
tm_pack build packs --out "$tmp/pack.json" --key "$key" --publish "$OUT_PACKS" >/dev/null
tm_pack verify "$tmp/pack.json" --pubkey "$pubkey" >/dev/null \
  || die "the built pack does not verify against the trusted public key (wrong key pair?)"

mkdir -p "$OUT_BUILD"
echo "$pubkey" > "$OUT_BUILD/pack.pubkey"
say "pack: $(sed -n 's/.*"hash":"\([0-9a-f]*\)".*/\1/p' "$OUT_PACKS/latest.json") ($(wc -c < "$tmp/pack.json") bytes)"
