#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MANIFEST="${ROOT_DIR}/Cargo.toml"

for crate_lib in "${ROOT_DIR}"/crates/*/src/lib.rs; do
  grep -q '#!\[forbid(unsafe_code)\]' "$crate_lib" || {
    echo "Missing #![forbid(unsafe_code)] in $crate_lib" >&2
    exit 1
  }
done

cargo fmt --manifest-path "$MANIFEST" --all -- --check
cargo clippy --manifest-path "$MANIFEST" --workspace --all-targets -- -D warnings
cargo test --manifest-path "$MANIFEST" --workspace -- --nocapture
