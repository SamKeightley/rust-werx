<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# 04. Upstream Adoption Strategy, Policy Compliance & Adversarial Stress Plan

## 1. Why Arguments Alone Fail Upstream—and How to Win via Empirical Wedges

Proposing a wholesale replacement of `rustc` or LLVM via an RFC will almost certainly be rejected
due to reviewer bandwidth, risk aversion, and ecosystem inertia. Instead, `rust-werx` uses a
**four-stage empirical wedge strategy** where working artifacts precede persuasion:

1. **Wedge 1 — Standalone Drop-In `cargo werx` Daemon (Zero Permission Needed):**
   Ship `werx` as a drop-in command that compiles unmodified Cargo workspaces in sub-second dev
   cycles and passes Crater builds. Developers adopt `cargo werx check` and `cargo werx test`
   voluntarily for inner-loop speed—just as the ecosystem adopted `mold`, `wild`, and `sccache`.
2. **Wedge 2 — Executable Oracle Contributions to `T-opsem` / `T-types`:**
   Use our 3-way differential bisimulation harness (`rustc + Miri` vs. `MiniRust` vs. `werx`) to
   surface minimized 10-line soundness bugs and specification gaps in `a-mir-formality` and FLS.
   Concrete minimized bug reports earn immediate credibility with `T-types` and `T-opsem`.
3. **Wedge 3 — Isolated MIR / Polonius / DBM Micro-Passes:**
   Backport proven, bite-sized wins (such as `werx-refine`'s $O(V^2)$ DBM bounds-check eliminator
   or Tier-A bitmask fast-path pre-filtering before NLL/Polonius) as small, self-contained PRs.
4. **Wedge 4 — Edition-Gated Surface Proposals (`?Move`, `?Leak`, `view`):**
   Only after `werx` demonstrates real-world kernel and async ergonomic wins on unmodified +
   opt-in code do we submit tightly scoped Major Change Proposals (MCPs).

## 2. Mirroring `rust-lang/rust` Commit, Tidy & Forge LLM Guidelines

To ensure commits in `rust-werx` remain clean and upstream-compatible:
* **SPDX & Licensing:** Dual `MIT OR Apache-2.0` header on every source and doc file (`REUSE.toml`
  and `x.py test tidy` compliant).
* **Formatting & Safety:** `max_width = 100` (`rustfmt.toml`), LF line endings, zero external crate
  bloat, and workspace-wide `#![forbid(unsafe_code)]`.
* **Atomic Commits:** Focused imperative commit subjects (`<= 72` chars), motivation-first commit
  bodies, and exhaustive edge-case tests in the same commit.
* **Rust Forge LLM Policy Awareness (`forge.rust-lang.org/policies/llm-usage.html`):**
  Upstream `rust-lang/rust` strictly bans undisclosed LLM-generated code, bans LLM-written PR
  descriptions/comments/`// SAFETY` blocks/diagnostics, and requires prior reviewer buy-in + manual
  human authorship on soundness-critical upstream PRs. Therefore:
  - Full-speed autonomous R&D lives inside `werx/` on `SamKeightley/rust-werx` with transparent
    provenance.
  - Any surgical patch eventually submitted upstream to `rust-lang/rust` must be hand-curated,
    hand-described by you, minimal in diff size, and explicitly disclosed per Forge rules.

## 3. Six-Vector Adversarial Stress-Test Matrix

Every phase of `werx` must survive six real-world pathology vectors found across crates.io:

1. **`unsafe` Pointer Provenance & Aliasing Tricks:** Intrusive linked lists (`tokio`), tagged
   pointers (`crossbeam-epoch`), and uninitialized padding (`zerocopy` / `bytemuck`).
   *Guardrail:* Laminar Strata demotion and linear `MemToken` splitting fall back conservatively to
   pinned raw-memory provenance whenever an address is cast to a raw pointer (`RefToRawPtr`).
2. **Panic Unwinding Across Destination-Passing (`S1CallerDps`) Slots:** Partial struct
   initialization where field 2 panics after field 1 was written in place.
   *Guardrail:* Per-field transitive drop flags ensure initialized sibling fields drop in reverse
   declaration order without double-dropping uninitialized slots.
3. **Host `proc_macro` Shared Libraries & `build.rs` C FFI:** Crates invoking `serde_derive` or
   linking `cc`-built C archives.
   *Guardrail:* Content-hashed out-of-process `proc_macro` RPC/Wasm bridge + ULSC `ulsc-c11` C
   docking (or direct COFF/ELF static archive ingestion in `werx-linker`).
4. **Pathological Trait Recursion & Autoderef Chains:** Deep smart-pointer chains and blanket
   `Deref` impls (`tests/ui/autoderef`).
   *Guardrail:* Explicit recursion budget $N_{\text{limit}}$ and strict topological acyclicity
   check (`child_wid < parent_wid`) inside `werx-pce-kernel`.
5. **Arithmetic Overflow in Bounds Proofs:** `i + offset` wrapping around `usize::MAX` in slice
   indexing (`buf[i + 3]`).
   *Guardrail:* `DifferenceBoundDomain` uses checked `i64` relaxation and requires explicit
   no-wrap guards (`AddCheckedU64`) verified via `QF_ABV` SMT assertions.
6. **Macro Hygiene Shadowing & Recursive Globs:** Mutually recursive `use a::*; use b::*;` paired
   with nested `macro_rules!` `$ ident` captures.
   *Guardrail:* Monotonic lattice termination bound + Flatt maximal-subset ambiguity trap.
