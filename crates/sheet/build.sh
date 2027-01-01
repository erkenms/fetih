#!/usr/bin/env bash
# Builds what runs in a browser, into build/sheet: the program that draws heroes' pages, and the
# whole game for /play. It needs `rustup target add wasm32-unknown-unknown` and `cargo install
# wasm-bindgen-cli --version 0.2.130`; deploy/programs.nix does the same with Nix's.
set -euo pipefail
cd "$(dirname "$0")/../.."
target=${CARGO_TARGET_DIR:-target}
# Each by itself: the game wants more of the client than the pages do.
build() {
  cargo build --release --target wasm32-unknown-unknown -p "$1"
  wasm-bindgen --target web --no-typescript --out-dir build/sheet \
    "$target/wasm32-unknown-unknown/release/$1.wasm"
}
build sheet
# Every browser that has WebGPU has these.
RUSTFLAGS=-Ctarget-feature=+simd128 build play
