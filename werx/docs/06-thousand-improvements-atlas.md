<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# 06. The 1,000-Improvement Atlas for Rust (`20 Domains x 50 Micro-Upgrades`)

If you try to "make 1,000 improvements to Rust" by proposing 1,000 new syntax keywords or isolated
peephole hacks, you create an incoherent C++-scale language surface. Instead, 1,000 durable
improvements organize naturally as **5 architectural strata $\times$ 4 orthogonal domains $\times$
50 surgical, measurable micro-upgrades**—where **~750 apply completely invisibly to unmodified
existing Rust code**, **~150 harden tooling/build/supply-chain determinism**, and only **~100 are
opt-in systems extensions** (capabilities, linearity, SoA views, refinement proofs).

---

## Stratum I: Zero-Overhead Compilation & Incremental Graph (`#001–#200`)

### Domain 1: Lexical, Syntax & Cache-Packed SoA Representation (`#001–#050`)
* `#001–#010` **SIMD Chunked Ingestion:** 32/64-byte SIMD whitespace/comment skipping, branchless
  UTF-8 validation, SWAR integer literal parsing, and zero-copy slice spans.
* `#011–#020` **Deterministic Lock-Free Interning:** Per-shard arena interning merged in canonical
  lexicographic `SymbolId` order (zero `FxHash` seed drift across OSes).
* `#021–#035` **Pointer-Free SoA AST (`FlatSyntaxStore`):** 16–24 byte dense node records, side-table
  attribute/doc-comment planes (cold metadata never pollutes hot typecheck cache lines), and arena
  slab recycling.
* `#036–#050` **Lossless Incremental Reparsing:** Function-body delimiter skipping during Phase-2
  header scans, byte-range damage confinement, and SIMD brace-balance recovery on syntax errors.

### Domain 2: Macro Hygiene, `proc_macro` & Build Script Isolation (`#051–#100`)
* `#051–#065` **Set-of-Scopes Hygiene (`macro_rules!`):** Bitset fast-paths for `<64` scope marks,
  `$crate` anchor caching, Tarski fixed-point glob convergence, and hygiene ambiguity pinpointing.
* `#066–#080` **Deterministic Wasm/RPC `proc_macro` Sandbox:** Precompiled Wasm `#[derive]`
  execution (no host `.dll`/`.so` ABI mismatch, zero filesystem/network exfiltration during builds,
  content-addressed token-stream memoization across clean checkouts).
* `#081–#100` **`build.rs` Elimination & Native C Docking:** Declarative `cfg`/target probing,
  in-process `ulsc-c11` header/source ingestion (replacing `bindgen` + `cc` subprocess spawns for
  pure C11 libraries), and hermetic environment-variable dependency tracking.

### Domain 3: Workspace Pipelining & 128-Bit BCAST Semantic Hashing (`#101–#150`)
* `#101–#115` **Crate-Barrier Elimination:** Workspace-wide `WorkspaceEnv` signature freezing so
  all function bodies in a 300-crate DAG compile concurrently without `.rmeta` serialization waits.
* `#116–#135` **Alpha-Invariant BCAST Incremental Cutoff (`werx-bcast`):** De Bruijn local-binder
  hashing so comments, formatting, doc edits, and local variable renames cause **zero** recompiles;
  split signature-hash vs. body-hash dependency edges.
* `#136–#150` **Zero-Copy Memory-Mapped Artifact Cache:** Persistent CAS (Content-Addressable Store)
  for `PceUnit` certificates, RVSDG regions, and pre-relocated machine-code thunks.

### Domain 4: Polymorphism Deduplication & Generic Bloat Control (`#151–#200`)
* `#151–#165` **ABI-Equivalence Class Monomorphization:** Sharing one native machine-code body
  across instantiations with identical physical layout and drop/op witnesses (`Vec<&A>` vs
  `Vec<&B>`, transparent `Newtype(u64)` wrappers, phantom type markers).
* `#166–#180` **Register-Witness (`LayoutWitness`) Cold-Path Polymorphism:** Compiling cold/dev
  generics once by passing `(size, align, drop_fn)` in registers (`rustc -Zpolymorphize` taken to
  completion without MIR limitations).
* `#181–#200` **Non-Generic Inner-Function Outlining (Auto-Momomorphization):** Automatically
  hoisting type-independent tails out of `fn foo<P: AsRef<Path>>(p: P)` without manual inner-fn
  boilerplate.

---

## Stratum II: Automatic Runtime Uplift for Unmodified Rust (`#201–#400`)

### Domain 5: Destination-Passing Style (`S1CallerDps`) & Aggregate Placement (`#201–#250`)
* `#201–#215` **Guaranteed RVO / NRVO Across Branches:** Constructing structs, enums, arrays, and
  `Result<Large, Err>` payloads directly in caller-allocated stack/heap destination slots.
* `#216–#230` **Debug-Build Parity (`-O0` Without `memcpy` Storms):** Emitting DPS slot writes even
  in unoptimized dev builds so games, simulations, and parsers run near release speed during debug.
* `#231–#250` **Async `Future` State-Machine Compaction:** Live-range-disjoint `.await` local slot
  coloring, Niche packing across nested `async fn` frames, and in-place `Box::pin(async { ... })`
  heap construction without stack-to-heap copy spikes.

### Domain 6: ULSC Laminar Strata (`S0..S3`) & Perceus Heap Reuse (`#251–#300`)
* `#251–#265` **`S0FrameLocal` Stack Demotion:** Automatically turning non-escaping `Box::new`,
  `vec![...]`, `String::from`, and `Arc::new` (when thread-confined) into stack allocations.
* `#266–#280` **`S0LoopScratch` Monotonic Latch Rewind:** Detecting per-iteration temporary `Vec` /
  `String` allocations that die before the loop latch and binding them to an $O(1)$ bump cursor.
* `#281–#300` **`S2PerceusReuse` In-Place Drop-Slot Reuse:** Pairing unique (`iso`) value drops
  with same-size/align allocations in enum/tree transforms (`Expr::Add(Box<Expr>, Box<Expr>)`) to
  mutate memory in place with zero allocator traffic.

### Domain 7: Decidable Bounds Proving (`werx-refine`) & Panic Elimination (`#301–#350`)
* `#301–#320` **$O(V^2)$ Difference-Bound Matrix (DBM) Elision:** Proving `buf[i + k]`, chunked
  slices, binary-search midpoints, and ring-buffer masks (`idx & (cap - 1)`) panic-free before
  codegen.
* `#321–#335` **Arithmetic No-Wrap Promotion:** Proving `i + 1` cannot wrap under loop trip-count
  guards, upgrading checked additions to single-cycle hardware instructions cleanly.
* `#336–#350` **Dead Panic Landing-Pad Pruning:** Eliminating `core::panicking` format tables and
  DWARF/SEH unwind edges from proven-total functions—shrinking `#![no_std]` and Wasm binaries.

### Domain 8: Columnar AoS-to-SoA & Portable `SimdTile` Vectorization (`#351–#400`)
* `#351–#365` **64-Byte Aligned Multi-Plane `SoaPlanePlan`:** Single-allocation cache-line-aligned
  field planes eliminating per-field `Vec` capacity/length triplication.
* `#366–#385` **RVSDG `SimdTile` Strip-Mining:** Width-parametric vector loops lowering cleanly to
  AVX2, AVX-512, NEON, SVE2, or WASM SIMD128 without LLVM SLP vectorizer fragility.
* `#386–#400` **Branchless Predicated Masking & Gather Avoidance:** Turning short-circuiting math
  loops over contiguous slices into masked register blends with proven non-faulting tail handling.

---

## Stratum III: Soundness, Verification & Formal Operational Semantics (`#401–#600`)

### Domain 9: Linear-Time Proof-Carrying Elaboration (`werx-pce-kernel`) (`#401–#450`)
* `#401–#420` **Untrusted Solver / Trusted $O(N)$ Kernel Split:** Separating heuristic trait/type
  search from a `<3,000`-LOC `#![forbid(unsafe_code)]` kernel verifying every `PceUnit` in linear
  time—eliminating silent compiler soundness regressions (like historical lifetime-extension bugs).
* `#421–#435` **Pre-Indexed Trait Discrimination Trees:** Sub-microsecond coherence, orphan-rule,
  and associated-type projection lookup without exponential trait-solver backtracking stalls.
* `#436–#450` **Syntax-Directed Coercion & Autoderef Certificates:** Explicit `CoreAdjStep` traces
  making implicit coercions, two-phase borrows, and `!` fallback auditable by external tools.

### Domain 10: Next-Gen Borrow Checking (Polonius, Views & Interior Mutability) (`#451–#500`)
* `#451–#465` **Zero-Penalty Conditional Return Borrows (Polonius Parity):** Accepting classic
  `get_or_insert` map lookups where a mutable borrow only survives along the `Some` return arm,
  verified in $O(N)$ via `PreSolvedOriginDag`.
* `#466–#485` **Disjoint Field & Method View Contracts (`view`):** Letting helper methods declare
  which struct fields they read/mutate (`&view(self.mesh) mut Self`) so callers stop fighting
  whole-`&mut self` borrow-checker walls.
* `#486–#500` **Two-Speed Capability Bitmask Fast-Path:** Discharging 90%+ of structured acyclic
  functions via single-word 64-bit `RegionJoinMask` checks in nanoseconds.

### Domain 11: SMT Translation Validation & 3-Way Differential Bisimulation (`#501–#550`)
* `#501–#520` **`QF_ABV` Per-Function Translation Validation (`werx-rvsdg`):** Bit-precise SMT
  equivalence verification (with poison/UB implication `src_defined => tgt_defined && eq`) across
  every RVSDG optimization rule.
* `#521–#535` **Tree Borrows + MiniRust Live Oracle (`werx-bisim`):** Continuous 3-way trace
  bisimulation catching aliasing, padding, uninitialized-byte, and raw-pointer provenance drift.
* `#536–#550` **Automated AST/RVSDG Delta Shrinking:** Reducing any miscompilation or diagnostic
  divergence across 20,000+ `tests/ui` cases to a minimal `<12`-line reproduction automatically.

### Domain 12: Auditable `unsafe`, Hardware Axioms & Memory Model (`#551–#600`)
* `#551–#565` **Structured `@invariant` Unsafe Contracts:** Machine-checked pre/post-condition
  obligations (`valid_ptr`, `aligned`, `initialized_len`, `disjoint`) replacing prose `// SAFETY:`
  comments that rot silently over refactors.
* `#566–#585` **Safe Transmute & Zero-Copy Layout Proofs:** Compiler-native layout bit-validity
  proofs superseding macro boilerplate in `bytemuck`/`zerocopy`.
* `#586–#600` **First-Class Volatile, MMIO & Weak-Memory Atomic Fence Modeling:** Explicit linear
  `IoToken` ordering in RVSDG so MMIO register writes in OS kernels (`rlinux-nrp`) can never be
  coalesced, hoisted, or duplicated.

---

## Stratum IV: Native Backend, Linker & Systems Expressiveness (`#601–#800`)

### Domain 13: Two-Tier Native Codegen Without LLVM (`#601–#650`)
* `#601–#620` **Tier-0 Sub-Millisecond Baseline Emitter:** Two-pass linear scan register allocation
  and direct x86-64 / AArch64 encoding (cross-pollinated with ULSC `ulsc-condense`) running 10x–30x
  faster than LLVM `-O0`.
* `#621–#635` **Tier-1 Equality-Saturation (`e-graph`) Optimizer:** Non-destructive rewrite search
  choosing optimal instruction schedules by latency/code-size cost without phase-ordering cliffs.
* `#636–#650` **Guaranteed Tail Calls (`become`) & Custom Calling Conventions:** Zero-stack-growth
  bytecode interpreters, state machines, and naked interrupt handlers across x86-64 and ARM64.

### Domain 14: Direct PE32+/ELF64 Binary Synthesis & Sub-20ms Hot-Patching (`#651–#700`)
* `#651–#670` **In-Memory Executable Synthesis (`werx-linker`):** Writing memory-mapped PE32+
  (Windows) and ELF64 (Linux) binaries directly from RVSDG thunks without spawning `link.exe`,
  `lld`, or serializing thousands of `.o` COFF/ELF object files.
* `#671–#685` **Sub-20ms Live Function Hot-Patching:** Indirection jump-table + epoch-quiescent
  code-page patching for live tests, game loops, and long-running services.
* `#686–#700` **Deterministic Bit-Identical Builds Across Hosts:** Canonical timestamp-zero,
  path-independent DWARF/PDB debug emission so builds on Walloon Windows and Linux CI hash
  bit-for-bit identically.

### Domain 15: Immobile (`?Move`), Linear (`?Leak`) & Zero-Pin Async (`#701–#750`)
* `#701–#715` **First-Class Immobile Types (`!Move`):** Self-referential structs, intrusive mutex
  wait-queues, and DMA descriptors constructed directly in place via DPS without `Pin<&mut T>`
  ceremony.
* `#716–#735` **True Linear Must-Consume Types (`!Leak`):** Compile-time prohibition of
  `mem::forget` and cyclic `Rc` leaks on transactions, capability guards, and hardware locks,
  enforced across unwind paths.
* `#736–#750` **Structured Scoped Async Concurrency:** Zero-allocation stack-pinned task nurseries
  that safely borrow non-`'static` stack locals across `.await` points without `Arc<Mutex<T>>`.

### Domain 16: Lexical Capabilities (`using`), Allocators & No-Ambient-Authority (`#751–#800`)
* `#751–#765` **`werx-abi-v1` Register-Passed Lexical Capabilities (`using`):** Zero-TLS-cost
  passing of `Alloc`, `Clock`, `Rng`, `Fs`, and `Trace` handles in `r10`/`r11` (`x15`/`x14` on
  ARM64), working seamlessly on `#![no_std]` bare metal.
* `#766–#785` **Fallible Allocation Ergonomics Everywhere:** First-class out-of-memory safety and
  bounded-arena (`S0`/`S2`) collection APIs for kernel (`rlinux-nrp`) and embedded targets.
* `#786–#800` **Supply-Chain Capability Auditing (ULSC 5-Ring Model):** `cargo werx audit-caps`
  statically proving a third-party parser crate cannot touch network sockets, filesystem paths, or
  ambient process env vars.

---

## Stratum V: Developer Experience, Diagnostics, Interop & AI Cortex (`#801–#1000`)

### Domain 17: Unified Compiler-LSP Daemon & Proof-Guided Diagnostics (`#801–#850`)
* `#801–#820` **Single Brain (`werx` == IDE Engine):** Eliminating the `rustc` vs `rust-analyzer`
  split (no double memory footprint, no diverging trait inference or false-positive red squiggles).
* `#821–#835` **Counterexample-Driven Diagnostics:** When a borrow, trait, or refinement check
  fails, displaying the exact minimal witness path or concrete index counterexample (`idx = len`
  when `window = 0`) rather than 80-line nested generic type walls.
* `#836–#850` **Time-Travel Macro & Coercion Inspector:** Instant hover/CLI expansion of hygiene
  scope marks, `CoreAdjStep` autoderef steps, and Laminar Stratum (`S0..S3`) allocation badges.

### Domain 18: Seamless C11/C23, Dekker (`.rsk`) & Zero-Glue Interop (`#851–#900`)
* `#851–#865` **Bidirectional Dekker / ULSC `.rsk` Lens (`werx-bcast`):** Lossless binary capsule
  sharing so Dekker and Rust modules link into one whole-program verified binary with cross-language
  inlining and Laminar Strata escape analysis.
* `#866–#885` **Direct ISO C11/C23 Header Ingestion (`ulsc-c11`):** Importing C headers with
  automatic nullability/bounds wrapper synthesis and cross-language LTO without LLVM bitcode skew.
* `#886–#900` **Stable Modular ABI Capsules (`#[repr(werx_abi)]`):** Version-resilient dynamic
  plugin boundaries with verified layout hashes—solving Rust's missing stable ABI problem cleanly.

### Domain 19: Built-In Verification, Fuzzing & Worst-Case Cost Budgets (`#901–#950`)
* `#901–#920` **Zero-Setup Property & Symbolic Testing (`cargo werx verify`):** Running bounded
  `QF_ABV` symbolic execution directly on Placement-RVSDG functions to prove absence of panics or
  arithmetic overflows on all 64-bit inputs in milliseconds.
* `#921–#935` **Static Stack-Depth & Worst-Case Allocation Budgets (`#[no_heap]`, `#[max_stack]`):**
  Call-graph verification of hard stack-byte ceilings and zero-global-heap invariants for interrupt
  handlers, audio DSP threads, and real-time controllers.
* `#936–#950` **Deterministic Concurrency Schedule Explorer:** Built-in Loom-style atomic
  interleaving exploration directly over RVSDG `MemToken` / atomic nodes without source rewrites.

### Domain 20: Structured AI Agent & Semantic VCS Integration (`#951–#1000`)
* `#951–#965` **BCAST Semantic Diff & Merge (Stria / Interlinked Ready):** Merging branches at the
  canonical `FlatSyntaxStore` + `Bcast128` level so formatting commits and variable renames never
  cause spurious text merge conflicts.
* `#966–#985` **Sub-100-Token Machine-Readable PCE Proof Queries:** Exposing compact JSON/MCP
  endpoints for exact symbol slices, `Bcast128` impact cones, capability footprints, and minimal
  failing `PceKernelEnv` witnesses—cutting LLM agent context waste by >10x.
* `#986–#1000` **Speculative Millisecond Patch Verification Gate:** Letting local multi-agent loops
  validate candidate function edits against the frozen `WorkspaceEnv` and `werx-pce-kernel` in
  `<5 ms` in memory before touching disk or Git history.
