#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
./scripts/build-web.sh
target="${CARGO_TARGET_DIR:-target}/dist"
mkdir -p "$target"
target=$(realpath "$target")
cd web
tsc --noEmit --strict --lib ESNext,DOM --module NodeNext --moduleResolution NodeNext host.d.ts assets.d.ts
npm pack --ignore-scripts --pack-destination "$target"
