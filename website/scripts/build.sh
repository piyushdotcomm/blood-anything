#!/usr/bin/env bash
# Builds the Blood-Anything website into website/dist/.
# Needs Blood 0.0.28, clang and wasm-ld (lld). Run from anywhere.
set -euo pipefail
cd "$(dirname "$0")/.."

BLOOD="${BLOOD:-blood}"
if ! command -v "$BLOOD" >/dev/null 2>&1 && [ -x /root/.blood-anything/toolchains/v0.0.28/blood ]; then
  BLOOD=/root/.blood-anything/toolchains/v0.0.28/blood
fi

"$BLOOD" pkg fetch
(cd islands/gate && "$BLOOD" build gate.bw_call -o gate.wasm --emit cdylib --target wasm32-unknown-unknown --opt z --lto full)
mkdir -p build
"$BLOOD" build site.main -o build/site
./build/site
