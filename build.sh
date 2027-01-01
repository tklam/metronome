#!/bin/sh
# Builds web/pkg. Needs the wasm32 target and a wasm-bindgen CLI matching Cargo.lock; see README.md.
set -e
cd "$(dirname "$0")"
cargo build --release --target wasm32-unknown-unknown
"${WASM_BINDGEN:-wasm-bindgen}" --target web --no-typescript --out-dir web/pkg \
  target/wasm32-unknown-unknown/release/parrotlet_metronome.wasm
echo "Built. Serve it with: python3 -m http.server 8080 --directory web"
