<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# `werx` — Proof-Carrying SoA & Placement-RVSDG Engine for Rust

`werx` is an isolated, `#![forbid(unsafe_code)]`, zero-dependency compiler and verification
workspace housed inside `rust-werx`. Its objective is to compile **unmodified existing Rust
applications** (Editions 2015 through 2024) without relying on `rustc`'s multi-IR query pipeline
or LLVM, while automatically uplifting compiled programs with compile-time and runtime
optimizations adapted from frontier systems research and the Dekker / ULSC architecture.

## Quick Verification

Because `werx/` declares its own standalone Cargo workspace with zero external crate or C++
dependencies, it builds and runs its unit and adversarial stress tests directly:

```sh
cargo test --manifest-path werx/Cargo.toml
```

## Workspace Crates (Phase 0)

| Crate | Responsibility |
|---|---|
| `werx-lexer` | Chunked UTF-8 lexical scanner and deterministic `SymbolId` interner |
| `werx-syntax-soa` | Cache-packed `FlatSyntaxStore` parser and Set-of-Scopes hygiene algebra |
| `werx-pce-kernel` | Linear-time $O(N)$ Proof-Carrying Elaboration (PCE) type/trait/borrow verifier |
| `werx-refine` | Decidable Difference-Bound Matrix (DBM) range & zero-panic index prover |
| `werx-rvsdg` | Placement-RVSDG IR, ULSC Laminar Strata (`S0..S3`), AoS-to-SoA planner & `QF_ABV` SMT emitter |

## Documentation Index

1. [`docs/01-architecture-and-dekker-bridge.md`](docs/01-architecture-and-dekker-bridge.md) —
   Workspace-wide signature freezing, unmodified-Rust automatic uplift, and Dekker/ULSC synergy.
2. [`docs/02-pce-calculus-and-hygiene.md`](docs/02-pce-calculus-and-hygiene.md) —
   Syntax-directed autoderef, coercion lattice, TLE, and Set-of-Scopes `macro_rules!` hygiene.
3. [`docs/03-rvsdg-laminar-strata-and-abi.md`](docs/03-rvsdg-laminar-strata-and-abi.md) —
   Placement-RVSDG, `?Move`/`?Leak`, Laminar Strata demotion, SoA planes, and `using` register ABI.
4. [`docs/04-upstream-strategy-and-stress-plan.md`](docs/04-upstream-strategy-and-stress-plan.md) —
   Upstream wedge strategy, Forge policy compliance, 3-way bisimulation, and stress-test matrix.
