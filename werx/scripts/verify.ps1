# SPDX-License-Identifier: MIT OR Apache-2.0
# Local Windows verification gate matching `werx/ci/werx-ci.yml`.

$ErrorActionPreference = "Stop"
$Manifest = Join-Path $PSScriptRoot "..\Cargo.toml"

Get-ChildItem (Join-Path $PSScriptRoot "..\crates\*\src\lib.rs") | ForEach-Object {
    $content = Get-Content $_.FullName -Raw
    if ($content -notmatch '#!\[forbid\(unsafe_code\)\]') {
        throw "Missing #![forbid(unsafe_code)] in $($_.FullName)"
    }
}

cargo fmt --manifest-path $Manifest --all -- --check
cargo clippy --manifest-path $Manifest --workspace --all-targets -- -D warnings
cargo test --manifest-path $Manifest --workspace -- --nocapture
