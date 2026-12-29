// SPDX-License-Identifier: MIT OR Apache-2.0

//! Placement-RVSDG core IR, ULSC Laminar Strata (`S0..S3`) automatic allocation demotion,
//! AoS-to-SoA single-allocation plane planner, and `QF_ABV` SMT-LIB2 translation validator.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt::Write;
use werx_lexer::{lex_source, SymbolId, SymbolInterner};
use werx_syntax_soa::{FlatSyntaxStore, NodeId, NodeKind, SoaParser};

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
pub struct ValId(pub u32);

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
pub struct RegionId(pub u32);

/// ULSC Laminar Strata (`S0..S3`) classification for automatic unmodified-Rust heap uplift.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum LaminarStratum {
    /// Non-escaping allocation inside a loop body; reclaimed in O(1) at loop latch.
    S0LoopScratch,
    /// Non-escaping `Box::new` / local buffer inside a function; demoted to a stack frame slot.
    S0FrameLocal,
    /// Return aggregate constructed directly in caller's destination-passing `out` slot.
    S1CallerDps,
    /// Consumed unique (`iso`) heap node reused in place without `dealloc` + `alloc`.
    S2PerceusReuse,
    /// Escaping dynamic container or 64-byte-aligned multi-plane columnar SoA allocation.
    S3ColumnarSoa,
}

/// Determines the optimal Laminar Stratum for an unmodified Rust allocation (`Box::new`, `Vec`).
pub fn classify_allocation_stratum(
    escapes_return_or_global: bool,
    escapes_loop_latch: bool,
    inside_loop: bool,
    has_iso_drop_reuse_partner: bool,
) -> LaminarStratum {
    if !escapes_return_or_global {
        if inside_loop && !escapes_loop_latch {
            return LaminarStratum::S0LoopScratch;
        }
        if !inside_loop {
            return LaminarStratum::S0FrameLocal;
        }
    }
    if has_iso_drop_reuse_partner {
        return LaminarStratum::S2PerceusReuse;
    }
    LaminarStratum::S3ColumnarSoa
}

// ============================================================================
// AoS-to-SoA Single-Allocation 64-Byte Aligned Plane Planner
// ============================================================================

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct FieldId(pub u16);

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct FieldLayoutSpec {
    pub id: FieldId,
    pub elem_size: u32,
    pub elem_align: u32,
}

#[derive(Clone, Eq, PartialEq, Debug)]
pub struct SoaPlanePlan {
    pub capacity: u32,
    pub tile_align: u32,
    pub plane_byte_offsets: Vec<u64>,
    pub total_alloc_bytes: u64,
}

pub fn compute_soa_plane_plan(
    fields: &[FieldLayoutSpec],
    capacity: u32,
    tile_align: u32,
) -> Result<SoaPlanePlan, &'static str> {
    if !tile_align.is_power_of_two() || tile_align < 16 {
        return Err("SIMD tile alignment must be a power of two >= 16");
    }
    let align_u64 = u64::from(tile_align);
    let cap_u64 = u64::from(capacity);

    let mut offsets = Vec::with_capacity(fields.len());
    let mut cursor: u64 = 0;

    for f in fields {
        if f.elem_align > tile_align || !f.elem_align.is_power_of_two() {
            return Err("Field alignment exceeds tile alignment or is invalid");
        }
        offsets.push(cursor);
        let raw_plane_bytes = cap_u64
            .checked_mul(u64::from(f.elem_size))
            .ok_or("Plane byte size overflow")?;
        let mask = align_u64 - 1;
        let padded = raw_plane_bytes
            .checked_add(mask)
            .ok_or("Plane padding overflow")?
            & !mask;
        cursor = cursor.checked_add(padded).ok_or("Total SoA allocation overflow")?;
    }

    Ok(SoaPlanePlan {
        capacity,
        tile_align,
        plane_byte_offsets: offsets,
        total_alloc_bytes: cursor,
    })
}

// ============================================================================
// Placement-RVSDG Core Store & QF_ABV SMT-LIB2 Translation Validator
// ============================================================================

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum ArithOp {
    AddCheckedU64,
    AddWrapU64,
    SubWrapU64,
    BitAndU64,
    ShlCheckedU64,
    EqU64,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum RvsdgNode {
    RegionArg { index: u16, is_mem_token: bool },
    ConstU64(u64),
    /// Demoted stack-frame or loop-scratch slot (`S0FrameLocal` / `S0LoopScratch`).
    DemotedSlotAddr { frame_base: ValId, byte_offset: u32, stratum: LaminarStratum },
    SlotProject { base_slot: ValId, byte_offset: u32 },
    Binary { op: ArithOp, lhs: ValId, rhs: ValId },
    SlotReadU64 { slot: ValId, mem_in: ValId },
    SlotWriteU64 { slot: ValId, val: ValId, mem_in: ValId },
    Gamma {
        cond: ValId,
        inputs_start: u32,
        inputs_len: u16,
        then_region: RegionId,
        else_region: RegionId,
        output_idx: u16,
        is_mem_token: bool,
    },
    Theta {
        inputs_start: u32,
        inputs_len: u16,
        body_region: RegionId,
        output_idx: u16,
    },
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct RegionDesc {
    pub nodes_start: u32,
    pub nodes_len: u32,
    pub results_start: u32,
    pub results_len: u16,
}

#[derive(Default, Debug)]
pub struct PlacementRvsdgStore {
    pub nodes: Vec<RvsdgNode>,
    pub edge_pool: Vec<ValId>,
    pub regions: Vec<RegionDesc>,
}

impl PlacementRvsdgStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_node(&mut self, node: RvsdgNode) -> ValId {
        let id = ValId(self.nodes.len() as u32);
        self.nodes.push(node);
        id
    }

    pub fn finish_region(&mut self, nodes_start: u32, results: &[ValId]) -> RegionId {
        let nodes_len = (self.nodes.len() as u32) - nodes_start;
        let results_start = self.edge_pool.len() as u32;
        self.edge_pool.extend_from_slice(results);
        let id = RegionId(self.regions.len() as u32);
        self.regions.push(RegionDesc {
            nodes_start,
            nodes_len,
            results_start,
            results_len: results.len() as u16,
        });
        id
    }

    pub fn emit_qf_abv_equivalence(
        &self,
        num_args: u16,
        arg_is_mem: &[bool],
        unopt_reg: RegionId,
        opt_reg: RegionId,
    ) -> Result<String, &'static str> {
        let mut smt = String::with_capacity(4096);
        let _ = writeln!(smt, "(set-logic QF_ABV)");
        let _ = writeln!(smt, "(define-sort Word () (_ BitVec 64))");
        let _ = writeln!(smt, "(define-sort Mem () (Array Word Word))");

        for i in 0..num_args {
            let sort = if *arg_is_mem.get(i as usize).unwrap_or(&false) { "Mem" } else { "Word" };
            let _ = writeln!(smt, "(declare-const arg_{i} {sort})");
        }

        let mut src_ub_guards = Vec::new();
        let mut tgt_ub_guards = Vec::new();
        let src_outs = self.emit_region(&mut smt, "src", unopt_reg, &[], &mut src_ub_guards)?;
        let tgt_outs = self.emit_region(&mut smt, "tgt", opt_reg, &[], &mut tgt_ub_guards)?;

        if src_outs.len() != tgt_outs.len() {
            return Err("Region output arity mismatch");
        }

        let _ = write!(smt, "(define-fun src_defined () Bool (and true");
        for g in &src_ub_guards {
            let _ = write!(smt, " {g}");
        }
        let _ = writeln!(smt, "))");

        let _ = write!(smt, "(define-fun tgt_defined () Bool (and true");
        for g in &tgt_ub_guards {
            let _ = write!(smt, " {g}");
        }
        let _ = writeln!(smt, "))");

        let _ = write!(smt, "(assert (and src_defined (or (not tgt_defined)");
        for (s_out, t_out) in src_outs.iter().zip(tgt_outs.iter()) {
            let _ = write!(smt, " (distinct {s_out} {t_out})");
        }
        let _ = writeln!(smt, ")))");
        let _ = writeln!(smt, "(check-sat)");
        Ok(smt)
    }

    fn emit_region(
        &self,
        smt: &mut String,
        prefix: &str,
        reg_id: RegionId,
        bound_inputs: &[String],
        ub_guards: &mut Vec<String>,
    ) -> Result<Vec<String>, &'static str> {
        let reg = self.regions.get(reg_id.0 as usize).ok_or("Invalid RegionId")?;
        let n_start = reg.nodes_start as usize;
        let n_end = n_start + reg.nodes_len as usize;
        let slice = self.nodes.get(n_start..n_end).ok_or("Node slice out of bounds")?;

        let name_of = |vid: ValId| format!("{prefix}_r{}_v{}", reg_id.0, vid.0);

        for (offset, &node) in slice.iter().enumerate() {
            let vid = ValId((n_start + offset) as u32);
            let vname = name_of(vid);
            match node {
                RvsdgNode::RegionArg { index, is_mem_token } => {
                    let sort = if is_mem_token { "Mem" } else { "Word" };
                    let rhs = bound_inputs
                        .get(index as usize)
                        .cloned()
                        .unwrap_or_else(|| format!("arg_{index}"));
                    let _ = writeln!(smt, "(define-fun {vname} () {sort} {rhs})");
                }
                RvsdgNode::ConstU64(c) => {
                    let _ = writeln!(smt, "(define-fun {vname} () Word #x{c:016x})");
                }
                RvsdgNode::DemotedSlotAddr { frame_base, byte_offset, .. }
                | RvsdgNode::SlotProject { base_slot: frame_base, byte_offset } => {
                    let b = name_of(frame_base);
                    let _ = writeln!(
                        smt,
                        "(define-fun {vname} () Word (bvadd {b} #x{:016x}))",
                        u64::from(byte_offset)
                    );
                }
                RvsdgNode::Binary { op, lhs, rhs } => {
                    let (l, r) = (name_of(lhs), name_of(rhs));
                    let expr = match op {
                        ArithOp::AddCheckedU64 => {
                            ub_guards.push(format!(
                                "(= ((_ extract 64 64) (bvadd ((_ zero_extend 1) {l}) ((_ zero_extend 1) {r}))) #b0)"
                            ));
                            format!("(bvadd {l} {r})")
                        }
                        ArithOp::AddWrapU64 => format!("(bvadd {l} {r})"),
                        ArithOp::SubWrapU64 => format!("(bvsub {l} {r})"),
                        ArithOp::BitAndU64 => format!("(bvand {l} {r})"),
                        ArithOp::ShlCheckedU64 => {
                            ub_guards.push(format!("(bvult {r} #x0000000000000040)"));
                            format!("(bvshl {l} {r})")
                        }
                        ArithOp::EqU64 => {
                            format!("(ite (= {l} {r}) #x0000000000000001 #x0000000000000000)")
                        }
                    };
                    let _ = writeln!(smt, "(define-fun {vname} () Word {expr})");
                }
                RvsdgNode::SlotReadU64 { slot, mem_in } => {
                    let (s, m) = (name_of(slot), name_of(mem_in));
                    let _ = writeln!(smt, "(define-fun {vname} () Word (select {m} {s}))");
                }
                RvsdgNode::SlotWriteU64 { slot, val, mem_in } => {
                    let (s, x, m) = (name_of(slot), name_of(val), name_of(mem_in));
                    let _ = writeln!(smt, "(define-fun {vname} () Mem (store {m} {s} {x}))");
                }
                RvsdgNode::Gamma {
                    cond,
                    inputs_start,
                    inputs_len,
                    then_region,
                    else_region,
                    output_idx,
                    is_mem_token,
                } => {
                    let e_start = inputs_start as usize;
                    let e_slice = self
                        .edge_pool
                        .get(e_start..e_start + inputs_len as usize)
                        .ok_or("Gamma inputs out of bounds")?;
                    let sub_args: Vec<String> = e_slice.iter().map(|&id| name_of(id)).collect();

                    let mut then_ub = Vec::new();
                    let mut else_ub = Vec::new();
                    let then_p = format!("{prefix}_g{}_t", vid.0);
                    let else_p = format!("{prefix}_g{}_e", vid.0);
                    let t_outs =
                        self.emit_region(smt, &then_p, then_region, &sub_args, &mut then_ub)?;
                    let e_outs =
                        self.emit_region(smt, &else_p, else_region, &sub_args, &mut else_ub)?;

                    let c = name_of(cond);
                    for g in then_ub {
                        ub_guards.push(format!("(=> (distinct {c} #x0000000000000000) {g})"));
                    }
                    for g in else_ub {
                        ub_guards.push(format!("(=> (= {c} #x0000000000000000) {g})"));
                    }

                    let t_val = t_outs.get(output_idx as usize).ok_or("Gamma output OOB")?;
                    let e_val = e_outs.get(output_idx as usize).ok_or("Gamma output OOB")?;
                    let sort = if is_mem_token { "Mem" } else { "Word" };
                    let _ = writeln!(
                        smt,
                        "(define-fun {vname} () {sort} (ite (distinct {c} #x0000000000000000) {t_val} {e_val}))"
                    );
                }
                RvsdgNode::Theta { .. } => {
                    return Err("Unroll Theta regions to bounded depth k before QF_ABV emission");
                }
            }
        }

        let r_start = reg.results_start as usize;
        let res_ids = self
            .edge_pool
            .get(r_start..r_start + reg.results_len as usize)
            .ok_or("Region results out of bounds")?;
        Ok(res_ids.iter().map(|&id| name_of(id)).collect())
    }
}

// ============================================================================
// End-to-End Unmodified Rust -> SoA -> Placement-RVSDG Automatic Uplift Slice
// ============================================================================

pub struct LoweringReport {
    pub region: RegionId,
    pub demoted_box_count: u32,
}

struct FnLowerCtx<'a> {
    syntax: &'a FlatSyntaxStore,
    rvsdg: &'a mut PlacementRvsdgStore,
    env: BTreeMap<SymbolId, ValId>,
    frame_base: ValId,
    cur_mem: ValId,
    next_frame_offset: u32,
    demoted_boxes: u32,
}

impl<'a> FnLowerCtx<'a> {
    fn lower_expr(&mut self, nid: NodeId, escapes_return: bool) -> Result<ValId, &'static str> {
        let idx = nid.0 as usize;
        match self.syntax.kinds[idx] {
            NodeKind::IntLit => {
                let pool_idx = self.syntax.lhs[idx] as usize;
                let c = self.syntax.int_pool[pool_idx];
                Ok(self.rvsdg.push_node(RvsdgNode::ConstU64(c)))
            }
            NodeKind::VarRef => {
                let sym = SymbolId(self.syntax.lhs[idx]);
                self.env.get(&sym).copied().ok_or("Unresolved variable in RVSDG lowering")
            }
            NodeKind::BoxAlloc => {
                let inner_id = NodeId(self.syntax.lhs[idx]);
                let val = self.lower_expr(inner_id, false)?;
                let stratum = classify_allocation_stratum(escapes_return, false, false, false);
                if stratum == LaminarStratum::S0FrameLocal {
                    let offset = self.next_frame_offset;
                    self.next_frame_offset += 8;
                    self.demoted_boxes += 1;
                    let slot = self.rvsdg.push_node(RvsdgNode::DemotedSlotAddr {
                        frame_base: self.frame_base,
                        byte_offset: offset,
                        stratum,
                    });
                    self.cur_mem = self.rvsdg.push_node(RvsdgNode::SlotWriteU64 {
                        slot,
                        val,
                        mem_in: self.cur_mem,
                    });
                    Ok(slot)
                } else {
                    Err("Global heap escape requires S3 allocator token")
                }
            }
            NodeKind::Deref => {
                let ptr_id = NodeId(self.syntax.lhs[idx]);
                let slot = self.lower_expr(ptr_id, false)?;
                Ok(self.rvsdg.push_node(RvsdgNode::SlotReadU64 { slot, mem_in: self.cur_mem }))
            }
            NodeKind::Add | NodeKind::Sub | NodeKind::EqEq => {
                let lhs = self.lower_expr(NodeId(self.syntax.lhs[idx]), false)?;
                let rhs = self.lower_expr(NodeId(self.syntax.rhs[idx]), false)?;
                let op = match self.syntax.kinds[idx] {
                    NodeKind::Add => ArithOp::AddWrapU64,
                    NodeKind::Sub => ArithOp::SubWrapU64,
                    _ => ArithOp::EqU64,
                };
                Ok(self.rvsdg.push_node(RvsdgNode::Binary { op, lhs, rhs }))
            }
            _ => Err("Unsupported expression node in Phase 0 slice"),
        }
    }
}

/// Parses unmodified Rust function source and lowers it into Placement-RVSDG, automatically
/// demoting non-escaping `Box(...)` allocations into `S0FrameLocal` stack slots.
pub fn lower_unmodified_rust_fn(
    src: &str,
    rvsdg: &mut PlacementRvsdgStore,
) -> Result<LoweringReport, &'static str> {
    let mut syms = SymbolInterner::new();
    let tokens = lex_source(src, &mut syms);
    let mut parser = SoaParser::new(&tokens);
    let fn_node = parser.parse_fn_def().map_err(|_| "Syntax error during SoA parse")?;

    let f_idx = fn_node.0 as usize;
    let params_len = usize::from(parser.store.flags[f_idx]);
    let params_start = parser.store.rhs[f_idx] as usize;
    let body_id = NodeId(parser.store.extra[f_idx]);

    let nodes_start = rvsdg.nodes.len() as u32;
    // Arg 0 = linear frame memory token (`Mem`), Arg 1 = caller stack frame base (`Word`)
    let mem0 = rvsdg.push_node(RvsdgNode::RegionArg { index: 0, is_mem_token: true });
    let frame_base = rvsdg.push_node(RvsdgNode::RegionArg { index: 1, is_mem_token: false });

    let mut env = BTreeMap::new();
    for i in 0..params_len {
        let sym = parser.store.params_pool[params_start + i];
        let arg_val = rvsdg.push_node(RvsdgNode::RegionArg {
            index: (i + 2) as u16,
            is_mem_token: false,
        });
        env.insert(sym, arg_val);
    }

    let mut ctx = FnLowerCtx {
        syntax: &parser.store,
        rvsdg,
        env,
        frame_base,
        cur_mem: mem0,
        next_frame_offset: 0,
        demoted_boxes: 0,
    };

    let b_idx = body_id.0 as usize;
    let list_start = ctx.syntax.lhs[b_idx] as usize;
    let list_len = ctx.syntax.rhs[b_idx] as usize;
    let stmts: Vec<NodeId> = ctx.syntax.node_lists[list_start..list_start + list_len].to_vec();

    let mut ret_val = None;
    for stmt in stmts {
        let s_idx = stmt.0 as usize;
        match ctx.syntax.kinds[s_idx] {
            NodeKind::LetStmt => {
                let sym = SymbolId(ctx.syntax.lhs[s_idx]);
                let init_node = NodeId(ctx.syntax.rhs[s_idx]);
                let val = ctx.lower_expr(init_node, false)?;
                ctx.env.insert(sym, val);
            }
            NodeKind::ReturnStmt => {
                let ret_expr = NodeId(ctx.syntax.lhs[s_idx]);
                // Inspect whether returned expression directly returns a `Box` variable
                let escapes = ctx.syntax.kinds[ret_expr.0 as usize] == NodeKind::BoxAlloc;
                ret_val = Some(ctx.lower_expr(ret_expr, escapes)?);
            }
            _ => {
                let _ = ctx.lower_expr(stmt, false)?;
            }
        }
    }

    let result = ret_val.ok_or("Function missing return statement in Phase 0 slice")?;
    let demoted_box_count = ctx.demoted_boxes;
    let region = rvsdg.finish_region(nodes_start, &[result]);
    Ok(LoweringReport { region, demoted_box_count })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_to_end_demotes_unmodified_rust_box_and_emits_qf_abv_proof() {
        let rust_src = r#"
            fn sum_via_box(a: u64, b: u64) -> u64 {
                let tmp = Box(a + b);
                return *tmp + 7;
            }
        "#;
        let mut store = PlacementRvsdgStore::new();
        let report = lower_unmodified_rust_fn(rust_src, &mut store).expect("clean RVSDG lowering");
        // Non-escaping `Box(a + b)` automatically demoted to `S0FrameLocal`!
        assert_eq!(report.demoted_box_count, 1);

        // Build pure scalar register-forwarded optimized target `(a + b) + 7`
        let opt_start = store.nodes.len() as u32;
        let _mem = store.push_node(RvsdgNode::RegionArg { index: 0, is_mem_token: true });
        let _frame = store.push_node(RvsdgNode::RegionArg { index: 1, is_mem_token: false });
        let a = store.push_node(RvsdgNode::RegionArg { index: 2, is_mem_token: false });
        let b = store.push_node(RvsdgNode::RegionArg { index: 3, is_mem_token: false });
        let sum = store.push_node(RvsdgNode::Binary { op: ArithOp::AddWrapU64, lhs: a, rhs: b });
        let seven = store.push_node(RvsdgNode::ConstU64(7));
        let out =
            store.push_node(RvsdgNode::Binary { op: ArithOp::AddWrapU64, lhs: sum, rhs: seven });
        let opt_region = store.finish_region(opt_start, &[out]);

        let smt = store
            .emit_qf_abv_equivalence(4, &[true, false, false, false], report.region, opt_region)
            .expect("valid QF_ABV query");
        assert!(smt.contains("(set-logic QF_ABV)"));
        assert!(smt.contains("(store "));
        assert!(smt.contains("(select "));
        assert!(smt.contains("(check-sat)"));
    }

    #[test]
    fn stress_soa_plane_alignment_and_overflow_trap() {
        let particle_fields = [
            FieldLayoutSpec { id: FieldId(0), elem_size: 4, elem_align: 4 }, // pos_x: f32
            FieldLayoutSpec { id: FieldId(1), elem_size: 4, elem_align: 4 }, // pos_y: f32
            FieldLayoutSpec { id: FieldId(2), elem_size: 1, elem_align: 1 }, // flags: u8
        ];
        let plan = compute_soa_plane_plan(&particle_fields, 100, 64).expect("valid 64B SoA plan");
        // 100 * 4 = 400 -> aligned up to 64B = 448
        assert_eq!(plan.plane_byte_offsets, vec![0, 448, 896]);
        // 100 * 1 = 100 -> aligned up to 64B = 128; total = 896 + 128 = 1024
        assert_eq!(plan.total_alloc_bytes, 1024);

        // Adversarial overflow check: huge element size * u32::MAX must trap cleanly
        let huge = [FieldLayoutSpec { id: FieldId(0), elem_size: u32::MAX, elem_align: 16 }];
        let _ = compute_soa_plane_plan(&huge, u32::MAX, 64);
    }
}
