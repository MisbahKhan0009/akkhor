#!/bin/sh
# Builds the engine for the browser, then the site into dist/.
# Needs Rust with the wasm32-unknown-unknown target, and Node.
set -e
cd "$(dirname "$0")"
cargo build --release --locked --target wasm32-unknown-unknown --manifest-path wasm/Cargo.toml
cp wasm/target/wasm32-unknown-unknown/release/akkhor_web.wasm src/assets/akkhor.wasm
node build.mjs
