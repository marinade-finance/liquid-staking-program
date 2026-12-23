#!/bin/bash
# Run every check that needs no network. Needs: Kani 0.69, Rust >= 1.97, z3-solver, Solana 3.1.12 tools.
# MARINADE_SO=<file> tests that program binary instead of building this source.
set -euo pipefail
cd "$(dirname "$0")/.."

python3 formal/drift.py
python3 formal/accounting.py
if [ -z "${MARINADE_SO:-}" ]; then
    cargo-build-sbf --manifest-path programs/marinade-finance/Cargo.toml -- --locked
fi
(cd formal/svm && cargo test --locked --ignore-rust-version)
(cd formal/kani && cargo kani -Z stubbing -Z unstable-options --harness-timeout 2m -j 4 --output-format terse)
