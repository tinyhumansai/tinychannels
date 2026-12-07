#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
cd "$root"
rustup toolchain install 1.99.0 --profile minimal --component llvm-tools-preview --no-self-update
export RUSTUP_TOOLCHAIN=1.99.0
scripts/test-client-e2e.sh --prepare-only
source target/tinychannels-client-e2e.env
.github/scripts/check-file-coverage.sh 90 coverage.json
