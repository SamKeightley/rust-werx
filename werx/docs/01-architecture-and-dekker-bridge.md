<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# 01. `rust-werx` Architecture & Bidirectional Dekker / ULSC Bridge

## 1. Non-Negotiable Compatibility Mandate

Every existing application written in standard Rust must compile unmodified under `rust-werx` and
receive both **compile-speed** and **runtime-performance** improvements automatically—without
requiring users to rewrite `Vec`, `Box`, `Future`, or trait bounds in a new dialect.

To achieve that, `rust-werx` separates **Surface Rust Elaboration** from the **Canonical Semantic
Core (Placement-RVSDG)**:

1. **Unmodified Rust Ingestion (Track 2 Uplift):** Standard Rust source parses into a Structure-of-
   Arrays (`FlatSyntaxStore`) buffer, resolves `macro_rules!` via Set-of-Scopes hygiene, and
   elaborates implicit coercions, autoderef chains, and borrows into explicit Proof-Carrying
   Elaboration (PCE) certificates checked in $O(N)$ linear time.
2. **Whole-Function Automatic Uplift Passes:** Once lowered into Placement-RVSDG, unmodified Rust
   code automatically benefits from:
   - **Destination-Passing Style (DPS) slot placement** (eliminating redundant stack `memcpy`s
     even in unoptimized `-O0` debug builds),
   - **Laminar Strata (`S0..S3`) escape demotion** (demoting non-escaping `Box`/`Vec` heap
     allocations to stack frames or monotonic loop-scratch regions),
   - **Perceus linear drop-slot reuse** (reusing uniquely owned `iso` heap allocations in place
     across match-and-reconstruct transforms),
   - **Difference-Bound Matrix (DBM) zero-panic indexing** (eliminating provably redundant bounds
     checks and panic landing-pad bloat),
   - **ABI-Equivalence Polymorphism & BCAST semantic hashing** (skipping duplicate generic codegen
     and comment/rename rebuild cascades).
3. **Opt-In Frontier Extensions (Track 1):** New or kernel-level modules can opt into disjoint
   `view` contracts, `?Move` / `?Leak` linearity, `SoaVec<T>`, and lexical `using` capabilities
   within the exact same binary and memory model.

## 2. Three-Phase Workspace Compilation (Eliminating Crate Serialization Stalls)

* **Phase 1 — Parallel SIMD Lex & SoA Parse:** All files across the workspace DAG lex and parse
  into `FlatSyntaxStore` concurrently.
* **Phase 2 — Global Signature & Layout Freeze:** Item headers, ADT layouts, trait discrimination
  trees, and BCAST signature hashes freeze into an immutable `WorkspaceEnv`.
* **Phase 3 — All-Crate Work-Stealing Body Queue:** All function bodies across upstream crates and
  the root binary elaborate, borrow-check, and lower to native machine code in one shared pool
  without `.rmeta` disk serialization barriers.

## 3. Bidirectional Cross-Pollination with Dekker & ULSC

### Dekker / ULSC Primitives Imported into `rust-werx`

| Dekker / ULSC Component | Role in `rust-werx` for Unmodified Rust |
|---|---|
| **Unboxed Laminar Strata (`S0..S3`) & M1–M24 Engine** | Automatically demotes non-escaping Rust heap allocations into `S0` loop-scratch rewind, `S0FrameLocal` stack slots, `S1` caller DPS, or `S2` Perceus slot reuse |
| **Whole-Function Capability Inference (`tag < val < mut < iso`)** | Infers `iso` uniqueness and last-use consumption inside Rust function bodies to turn copy-and-drop allocations into in-place mutations |
| **128-Bit BCAST RVSDG & Alpha-Invariant Hashing** | Canonicalizes IR nodes so formatting, comment edits, and local variable renames produce identical hashes with zero downstream recompilation |
| **`.rsk` Surface Lens & ISO C11/C23 Docking (`ulsc-c11`)** | Unifies Rust crates and `build.rs` C11 dependencies inside one verified semantic graph without opaque FFI optimization barriers |
| **Primordial Silicon Condenser (`ulsc-condense`)** | Provides direct x86-64 and AArch64 ELF64 / PE32+ emission from verified instruction axioms without LLVM |
| **Five-Ring Zero-Ambient-Authority Stdlib** | Enables static capability auditing of third-party crates (flagging unexpected network, filesystem, or `build.rs` authority) |

### `rust-werx` Advances Exported Back to Dekker

1. **Immediate Ecosystem Access for `.rsk`:** `werx`'s PCE calculus acts as the full Rust-edition
   ingestion engine for ULSC's `.rsk` lens, allowing Dekker workspaces to consume audited safe Rust
   crates directly.
2. **Linear-Time $O(N)$ PCE Certificates (`werx-pce-kernel`):** Gives `ulsc-verify` and
   `UlscCapsule` a microsecond linear verifier for trait witness DAGs and cyclic Polonius borrows.
3. **Microsecond DBM Bounds Prover (`werx-refine`):** Discharges arithmetic slice bounds in $O(V^2)$
   before invoking heavy SMT (`QF_ABV`) passes, accelerating Dekker's 3-stage self-hosting builds.
4. **20,000-Test `tests/ui` Conformance Crucible:** Stress-tests ULSC's operational memory, drop
   order, unwinding, and atomic semantics against fifteen years of real-world Rust corner cases.
