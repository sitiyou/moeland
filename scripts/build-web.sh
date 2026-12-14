#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
target=${CARGO_TARGET_DIR:-target}
version=$(awk '/^name = "wasm-bindgen"$/ {getline; gsub(/"/,"",$3); print $3}' Cargo.lock)
tool="$target/tools/bin/wasm-bindgen"
if [[ ! -x $tool ]] || [[ $("$tool" --version) != "wasm-bindgen $version" ]]; then
    cargo install --locked --root "$target/tools" --version "=$version" wasm-bindgen-cli
fi
cargo build --release --locked --target wasm32-unknown-unknown -p moeland-web
"$tool" --target web --out-dir web/pkg "$target/wasm32-unknown-unknown/release/moeland_web.wasm"
