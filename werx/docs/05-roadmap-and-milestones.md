<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# 05. `rust-werx` Phase 0–4 Execution Roadmap & Milestone Ledger

Because GitHub forks disable the repository Issues tab by default, this ledger serves as the
canonical in-tree milestone tracker (and mirrors the five milestone issues ready to sync once
Issues are toggled on in repository settings).

---

## Milestone 0: `#![forbid(unsafe_code)]` Core Bootstrap & Specs (Completed)

- [x] `werx/docs/01..06`: Architecture, Dekker/ULSC bridge, PCE calculus, Placement-RVSDG,
  upstream Forge/REUSE-compliant wedge strategy, 6-vector stress matrix, and 1,000-Improvement
  Atlas.
- [x] `werx-lexer`: 32-byte chunked UTF-8 lexical scanner and deterministic `BTreeMap` symbol
  interner.
- [x] `werx-syntax-soa`: Cache-packed `FlatSyntaxStore` parser and Matthew Flatt Set-of-Scopes
  `macro_rules!` hygiene engine.
- [x] `werx-pce-kernel`: Linear-time $O(N)$ trait witness DAG, coercion chain, Tier-A bitmask, and
  Tier-B Polonius origin-inclusion verifier.
- [x] `werx-refine`: Decidable $O(V^2)$ Difference-Bound Matrix (DBM) range and zero-panic slice
  index prover.
- [x] `werx-rvsdg`: Placement-RVSDG IR store, automatic unmodified-Rust `Box` -> `S0FrameLocal`
  Laminar Strata demotion slice, 64-byte AoS-to-SoA plane planner, and `QF_ABV` SMT-LIB2 emitter.
- [x] `werx/ci/werx-ci.yml`, `werx/scripts/verify.ps1`, and `werx/scripts/verify.sh` verification
  gates (`rustfmt`, `clippy -D warnings`, `#![forbid(unsafe_code)]`, and stress tests).

---

## Milestone 1: Full Rust 2015–2024 SoA Frontend & `WorkspaceEnv` Signature Freeze (In Progress)

- [x] Expand `FlatSyntaxStore` parser to top-level Rust `struct`, `enum`, `trait`, `impl`,
  generics/lifetimes, `mod`, `use` globs, and `macro_rules!` definitions/invocations.
- [x] Implement `TarskiNamespaceLattice` fixed-point solver for mutually recursive `use *` globs
  and item-producing macros.
- [x] Implement `werx-bcast` 128-bit alpha-invariant BCAST semantic hasher and `.rsk` binary
  capsule Dekker interchange bridge.
- [ ] Scale expression/pattern grammar (`match`, closures, `async`/`await`, slices, `where` clauses)
  to parse `../library/core` end-to-end.
- [ ] Build out-of-process content-hashed `proc_macro` Wasm/RPC bridge for legacy `#[derive]`
  crates (`serde`, `clap`, `tokio`).
- [ ] Wire Phase-2 `WorkspaceEnv` multi-crate parallel signature freezer over `Bcast128`.

---

## Milestone 2: PCE Elaborator, Two-Speed Borrow Solver & Automatic Laminar Strata Uplift

- [ ] Build `werx-elaborate` bidirectional type/coercion solver with quiescent literal/`!` fallback
  and ordered autoderef/autoref probing.
- [ ] Implement pre-indexed trait discrimination tree solver emitting acyclic `TraitWitnessNode`
  certificates.
- [ ] Implement Tier-A $O(N)$ structured capability bitmask solver + Tier-B demand-driven Polonius
  origin solver.
- [ ] Integrate ULSC whole-function capability inference (`tag < val < mut < iso`), automatic
  Laminar Strata (`S0..S3`) allocation demotion, and Perceus (`S2`) in-place drop-slot reuse for
  unmodified Rust code.
- [ ] Add conservative raw-pointer provenance fallback (`RefToRawPtr`) and per-field transitive
  unwind drop-flag elaboration.

---

## Milestone 3: Two-Tier Native x86-64/AArch64 Backend & Direct PE32+/ELF64 Linker

- [ ] Implement ABI-Equivalence Class generic code sharing + register-witness (`LayoutWitness`)
  polymorphism for dev and cold release paths.
- [ ] Build `werx-codegen` Tier-0 two-pass linear register allocator and native x86-64 / AArch64
  instruction emitter (cross-pollinated with ULSC `ulsc-condense` / `ulsc-codegen-native`).
- [ ] Build Tier-1 bounded equality-saturation RVSDG optimizer backed by `QF_ABV` SMT rule proofs
  and width-parametric `SimdTile` strip-mining.
- [ ] Build `werx-linker` direct memory-mapped PE32+ (Windows) and ELF64 (Linux) synthesizer with
  sub-20ms in-place function hot-patching and C static-archive ingestion.

---

## Milestone 4: 3-Way Differential Bisimulation (`tests/ui` + Miri), Dekker `.rsk` Bridge & `cargo werx`

- [ ] Build `werx-bisim` automated 3-way trace comparator (`rustc + Miri` vs. `MiniRust` vs.
  `werx`) with AST/IR delta shrinking across `../tests/ui`.
- [ ] Ship `cargo werx` drop-in workspace daemon for zero-config compilation of unmodified Cargo
  projects (Wedge 1).
- [ ] Connect `werx-bcast` `.rsk` capsules directly to `SamKeightley/dekker`'s `ulsc-lens` crate.
- [ ] Gate opt-in frontier extensions (`?Move`, `?Leak`, disjoint `view` borrows, `SoaVec<T>`, and
  lexical `using` capability ABI `werx-abi-v1`).
