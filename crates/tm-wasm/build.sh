#!/usr/bin/env bash
# Build the browser package for the PWA into crates/tm-wasm/pkg/ (gitignored).
#
#   crates/tm-wasm/build.sh               # signed-packs-only build (what ships)
#   FEATURES=dev-unsigned crates/tm-wasm/build.sh   # adds loadUnsigned, never ship
#
# Needs: rustup target wasm32-unknown-unknown, and wasm-bindgen-cli at exactly the
# wasm-bindgen version in Cargo.lock (the script tells you the install command).
# Uses wasm-opt (binaryen) to shrink the output if it is on PATH; optional.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

WB_VERSION="$(grep -A1 '^name = "wasm-bindgen"$' "$ROOT/Cargo.lock" | sed -n 's/^version = "\(.*\)"$/\1/p')"
if [ -z "$WB_VERSION" ]; then
  echo "could not read the wasm-bindgen version from Cargo.lock" >&2
  exit 1
fi
HAVE="$(wasm-bindgen --version 2>/dev/null | awk '{print $2}' || true)"
if [ "$HAVE" != "$WB_VERSION" ]; then
  echo "need wasm-bindgen-cli $WB_VERSION (found: ${HAVE:-none}). Install with:" >&2
  echo "  cargo install wasm-bindgen-cli --version $WB_VERSION --locked" >&2
  exit 1
fi

rustup target add wasm32-unknown-unknown >/dev/null 2>&1 || true

cd "$ROOT"
# Strip the symbol-name section (about 40% of the file) without touching the root
# Cargo.toml's profile, which other lanes share.
CARGO_PROFILE_RELEASE_STRIP=symbols \
  cargo build -p tm-wasm --target wasm32-unknown-unknown --release ${FEATURES:+--features "$FEATURES"}

rm -rf "$HERE/pkg"
wasm-bindgen --target web --out-dir "$HERE/pkg" --out-name tm_wasm \
  "$TARGET_DIR/wasm32-unknown-unknown/release/tm_wasm.wasm"

if command -v wasm-opt >/dev/null 2>&1; then
  wasm-opt -Os --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
    -o "$HERE/pkg/tm_wasm_bg.wasm" "$HERE/pkg/tm_wasm_bg.wasm"
fi

ENGINE_VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$ROOT/crates/tm-engine/Cargo.toml" | head -1)"
cat > "$HERE/pkg/package.json" <<JSON
{
  "name": "tm-wasm",
  "version": "$ENGINE_VERSION",
  "description": "TrailMedic protocol engine (WebAssembly)",
  "type": "module",
  "main": "tm_wasm.js",
  "types": "tm_wasm.d.ts",
  "files": ["tm_wasm.js", "tm_wasm.d.ts", "tm_wasm_bg.wasm", "tm_wasm_bg.wasm.d.ts"],
  "sideEffects": false,
  "license": "MIT"
}
JSON

echo "built $HERE/pkg (wasm gzipped: $(gzip -9c "$HERE/pkg/tm_wasm_bg.wasm" | wc -c) bytes):"
ls -l "$HERE/pkg"
