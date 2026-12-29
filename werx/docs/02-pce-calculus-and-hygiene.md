<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# 02. Proof-Carrying Elaboration (PCE) Calculus & Set-of-Scopes Hygiene

## 1. Set-of-Scopes Hygiene Algebra (`macro_rules!` Parity Without `rustc_expand`)

Every identifier token in `FlatSyntaxStore` carries dual scope sets $(S_{\text{item}},
S_{\text{local}})$ over interned `ScopeMark`s:

* **Invocation Flip:** Expanding macro $M$ at step $k$ allocates fresh mark $m_k$ and flips
  template-originating local contours via symmetric difference $S_{\text{local}} \oplus \{m_k\}$.
* **Mixed-Site Item Transparency:** For `macro_rules!`, $S_{\text{item}}$ preserves the call-site
  module contour unless anchored by `$crate` (which pins crate root $c_M$).
* **Maximal-Subset Binding Resolution:** Candidate binding $b$ matches reference $r$ iff
  $S_b \subseteq S_r$. Resolution selects the unique candidate $b^*$ such that $\forall b \in
  \text{Cand}(r),\; S_b \subseteq S_{b^*}$, reporting a deterministic ambiguity error if two
  distinct `DefId`s hold incomparable maximal subsets.
* **Tarski Fixed-Point Glob Loop:** Top-level `use M::*;` imports and item-position macro calls
  iterate monotonically over a join-semilattice until namespace quiescence.

## 2. Ordered Method Probing & Coercion Lattice

For $e_0.m(\vec{a})$, the elaborator constructs deref chain $\tau_0 \to \tau_1 \to \dots \to
\tau_k$ and probes receiver modes $[\tau_i, \&'\rho\tau_i, \&'\rho\,\text{mut}\,\tau_i,
\text{Unsize}(\tau_i)]$ at minimal deref depth $i^*$:

1. Inherent implementations across receiver modes at depth $i^*$ take strict priority over trait
   implementations at depth $i^*$.
2. Mutable autoref emits a `TwoPhaseBorrow` reservation, preserving compatibility with nested
   shared receiver reads (`v.push(v.len())`).
3. Unconstrained literal fallback (`{int} := i32`, `{float} := f64`) and Edition-parameterized `!`
   fallback run strictly at quiescent constraint frontiers after trait projection saturation.

## 3. Linear-Time $O(N)$ Semantic Kernel Verification

The fast elaborator emits a `PceUnit` containing:
* `TraitWitnessNode` entries sorted topologically (`child_id < parent_id`), verified by direct
  array indexing against `ImplHeader` obligations.
* `CoreAdjStep` coercion slices per expression node.
* Dual-tier `BorrowCertificate`:
  - **Tier-A (`StructuredBitmask`):** Verifies linear consumption parity across branch arms and
    non-overlapping 64-bit `view` masks in $O(1)$ bitwise operations per join.
  - **Tier-B (`PreSolvedOriginDag`):** Verifies pre-computed Polonius loan bitsets against seed
    loans, subset edges ($\mathcal{S}(\text{sub}) \subseteq \mathcal{S}(\text{sup})$), and kill
    sites ($\ell_{\text{killed}} \notin \mathcal{S}(\text{live})$) in one linear pass.
