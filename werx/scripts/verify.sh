#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MANIFEST="${ROOT_DIR}/Cargo.toml"

for crate_rs in "${ROOT_DIR}"/crates/*/src/lib.rs "${ROOT_DIR}"/crates/*/src/main.rs; do
  [ -f "$crate_rs" ] || continue
  grep -q '#!\[forbid(unsafe_code)\]' "$crate_rs" || {
    echo "Missing #![forbid(unsafe_code)] in $crate_rs" >&2
    exit 1
  }
done

cargo fmt --manifest-path "$MANIFEST" --all -- --check
cargo clippy --manifest-path "$MANIFEST" --workspace --all-targets -- -D warnings
cargo test --manifest-path "$MANIFEST" --workspace -- --nocapture
