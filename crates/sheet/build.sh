#!/usr/bin/env bash
# Builds the program that draws heroes' pages in a browser, into build/sheet.
# It needs `rustup target add wasm32-unknown-unknown` and `cargo install wasm-bindgen-cli
# --version 0.2.130`; deploy/programs.nix does the same with Nix's.
set -euo pipefail
cd "$(dirname "$0")/../.."
cargo build --release --target wasm32-unknown-unknown -p sheet
wasm-bindgen --target web --no-typescript --out-dir build/sheet \
  "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/sheet.wasm"
