<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# `werx` — Proof-Carrying SoA & Placement-RVSDG Engine for Rust

`werx` is an isolated, `#![forbid(unsafe_code)]`, zero-dependency compiler and verification
workspace housed inside `rust-werx`. Its objective is to compile **unmodified existing Rust
applications** (Editions 2015 through 2024) without relying on `rustc`'s multi-IR query pipeline
or LLVM, while automatically uplifting compiled programs with compile-time and runtime
optimizations adapted from frontier systems research and the Dekker / ULSC architecture.

## Quick Verification & CLI Self-Check

```sh
cargo test --manifest-path werx/Cargo.toml
cargo run --manifest-path werx/Cargo.toml -p werx-cli -- self-check

# Or run the full fmt + clippy (-D warnings) + unsafe-forbid + test gate:
./werx/scripts/verify.sh        # Linux / macOS
pwsh ./werx/scripts/verify.ps1  # Windows
```

## Workspace Crates (11-Crate `#![forbid(unsafe_code)]` Source-to-Executable Pipeline)

| Crate | Responsibility |
|---|---|
| `werx-lexer` | Chunked UTF-8 lexical scanner for Rust items, generics, lifetimes, macros & symbols |
| `werx-syntax-soa` | Cache-packed `FlatSyntaxStore` parser, Set-of-Scopes hygiene & Tarski fixed-point globs |
| `werx-workspace` | Phase-2 `WorkspaceEnv` parallel signature freezer, ABI-equiv classes & BCAST rebuild cutoff |
| `werx-elaborate` | PCE typechecker, ordered autoderef/coercion solver & Tier-A linearity/view bitmask elaborator |
| `werx-pce-kernel` | Trusted linear-time $O(N)$ Proof-Carrying Elaboration (PCE) type/trait/borrow verifier |
| `werx-refine` | Decidable Difference-Bound Matrix (DBM) range & zero-panic index prover |
| `werx-rvsdg` | Placement-RVSDG IR, `S0` stack/loop demotion, `S2` Perceus slot reuse, `Gamma`/`Theta` & SMT |
| `werx-bcast` | ULSC 128-bit alpha-invariant BCAST semantic hasher & `.rsk` binary capsule Dekker bridge |
| `werx-codegen` | Tier-0 LLVM-free x86-64 (SysV/Win64) & AArch64 condenser (`Gamma`/`Theta`) + silicon verifier |
| `werx-linker` | Direct PE32+ (Windows `.exe`) & ELF64 (Linux) synthesizer with in-place function hot-patching |
| `werx-cli` | Unified `cargo-werx` end-to-end driver compiling `.rs` -> verified PE32+/ELF64 + `.rsk` capsule |

## Documentation Index

1. [`docs/01-architecture-and-dekker-bridge.md`](docs/01-architecture-and-dekker-bridge.md) —
   Workspace-wide signature freezing, unmodified-Rust automatic uplift, and Dekker/ULSC synergy.
2. [`docs/02-pce-calculus-and-hygiene.md`](docs/02-pce-calculus-and-hygiene.md) —
   Syntax-directed autoderef, coercion lattice, TLE, and Set-of-Scopes `macro_rules!` hygiene.
3. [`docs/03-rvsdg-laminar-strata-and-abi.md`](docs/03-rvsdg-laminar-strata-and-abi.md) —
   Placement-RVSDG, `?Move`/`?Leak`, Laminar Strata demotion, SoA planes, and `using` register ABI.
4. [`docs/04-upstream-strategy-and-stress-plan.md`](docs/04-upstream-strategy-and-stress-plan.md) —
   Upstream wedge strategy, Forge policy compliance, 3-way bisimulation, and stress-test matrix.
5. [`docs/05-roadmap-and-milestones.md`](docs/05-roadmap-and-milestones.md) —
   Phase 0–4 milestone tracker and verification gates.
6. [`docs/06-thousand-improvements-atlas.md`](docs/06-thousand-improvements-atlas.md) —
   The 1,000-Improvement Atlas: 20 structural domains $\times$ 50 concrete upgrades across Rust.
