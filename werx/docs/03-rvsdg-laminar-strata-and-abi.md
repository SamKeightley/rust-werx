<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# 03. Placement-RVSDG, Laminar Strata Demotion, AoS-to-SoA & `using` ABI

## 1. Placement-RVSDG & Destination-Passing Slots

Instead of lowering aggregates to temporary stack `alloca`s followed by bitwise `memcpy` storms,
`werx-rvsdg` represents memory destinations (`SlotProject`) and disjoint aliasing permissions
(`MemToken`) as explicit SSA edges inside structured $\gamma$ (`if/else`) and $\theta$ (`loop`)
regions:

* **Zero-Copy Debug & Release Codegen:** Constructors initialize fields directly inside caller-
  provided `out` slots (`S1CallerDps`), removing `rustc`'s 5x–20x debug-build aggregate penalty.
* **Backwards-Compatible `?Move` and `?Leak`:** Legacy Rust generics retain implicit `T: Sized +
  Move + Leak` bounds, while immobile (`!Move`) and linear (`!Leak`) types forbid `Operand::Move`
  and `mem::forget` cleanly at the RVSDG level.

## 2. Automatic Laminar Strata (`S0..S3`) Demotion for Unmodified Rust

Adapted from ULSC's memory topology, `werx-rvsdg` classifies every allocation node in unmodified
Rust code across five deterministic strata:

1. **`S0LoopScratch`:** Allocation created inside a $\theta$-loop region whose derived pointers do
   not escape the iteration back-edge or function return -> lowered to an $O(1)$ bump-pointer
   reset at loop latch.
2. **`S0FrameLocal`:** Non-escaping `Box::new(x)` or fixed-bound `Vec` within a function body ->
   demoted directly to a stack frame slot with zero allocator calls.
3. **`S1CallerDps`:** Return-value aggregates -> constructed directly in caller's destination slot.
4. **`S2PerceusReuse`:** Consumed unique (`iso`) heap node paired with a same-size/align allocation
   in the same branch -> reuses the raw memory block in place without `dealloc` + `alloc`.
5. **`S3ColumnarSoa` / Global Heap:** Escaping dynamic containers; eligible for 64-byte-aligned
   multi-plane AoS-to-SoA layout (`SoaPlanePlan`) and `SimdTile` strip-mining.

## 3. Lexical Capability (`using`) Register ABI (`werx-abi-v1`)

* **0 capabilities:** Platform SysV / Win64 / AAPCS64 ABI unchanged.
* **1–2 capabilities:** Passed in dedicated capability registers (`r10`/`r11` on x86-64,
  `x15`/`x14` on AArch64), avoiding ELF/PE TLS lookup overhead and working on `#![no_std]` silicon.
* **3+ capabilities:** Single pointer in `r10` / `x15` to a 64-byte-aligned stack `CapFrame`.
