// SPDX-License-Identifier: MIT OR Apache-2.0

//! Tier-0 LLVM-free native x86-64 & AArch64 machine-code condenser (`werx-abi-v1`),
//! cross-pollinated with Dekker / ULSC's Primordial Silicon Condenser (`ulsc-condense`).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use werx_rvsdg::{ArithOp, PlacementRvsdgStore, RegionId, RvsdgNode, ValId};

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum TargetArch {
    X86_64SysV,
    X86_64Win64,
    AArch64,
}

/// Configuration for `werx-abi-v1` lexical `using` capability registers and demoted stack slots.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct CondenseConfig {
    pub target: TargetArch,
    /// Optional `RegionArg` index representing the hardware stack-frame base (`Some(1)` for
    /// functions lowered via `werx_rvsdg::lower_unmodified_rust_fn`).
    pub hardware_frame_arg: Option<u16>,
    /// Number of lexical `using` capabilities passed in dedicated registers (`r10`/`r11` on
    /// x86-64, `x15`/`x14` on AArch64).
    pub lexical_cap_count: u8,
}

impl CondenseConfig {
    pub fn default_for(target: TargetArch) -> Self {
        Self {
            target,
            hardware_frame_arg: Some(1),
            lexical_cap_count: 0,
        }
    }
}

/// Verified native machine-code artifact emitted directly from a Placement-RVSDG region.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct CondensedArtifact {
    pub target: TargetArch,
    pub code_bytes: Vec<u8>,
    pub aligned_frame_bytes: u32,
    pub pinned_cap_regs: Vec<u8>,
}

/// Condenses a Placement-RVSDG region directly into native x86-64 or AArch64 machine-code bytes
/// using a two-pass linear register allocator with zero LLVM dependency.
pub fn condense_region_tier0(
    store: &PlacementRvsdgStore,
    reg_id: RegionId,
    cfg: CondenseConfig,
) -> Result<CondensedArtifact, &'static str> {
    let reg = store
        .regions
        .get(reg_id.0 as usize)
        .ok_or("Invalid RegionId")?;
    let n_start = reg.nodes_start as usize;
    let n_len = reg.nodes_len as usize;
    let nodes = store
        .nodes
        .get(n_start..n_start + n_len)
        .ok_or("RVSDG nodes slice OOB")?;

    let r_start = reg.results_start as usize;
    let results = store
        .edge_pool
        .get(r_start..r_start + reg.results_len as usize)
        .ok_or("RVSDG results slice OOB")?;
    let ret_val = *results
        .first()
        .ok_or("Region must produce at least one scalar return value")?;

    // Pass 1: Scan required stack-frame byte capacity for `S0FrameLocal` demoted slots and
    // compute exact last-use indices for linear register recycling.
    let mut max_frame_end = 0u32;
    let mut last_use: BTreeMap<ValId, usize> = BTreeMap::new();

    for (offset, &node) in nodes.iter().enumerate() {
        let vid = ValId((n_start + offset) as u32);
        last_use.insert(vid, offset);
        match node {
            RvsdgNode::DemotedSlotAddr {
                frame_base,
                byte_offset,
                ..
            } => {
                last_use.insert(frame_base, offset);
                max_frame_end = max_frame_end.max(byte_offset + 8);
            }
            RvsdgNode::SlotProject { base_slot, .. } => {
                last_use.insert(base_slot, offset);
            }
            RvsdgNode::Binary { lhs, rhs, .. } => {
                last_use.insert(lhs, offset);
                last_use.insert(rhs, offset);
            }
            RvsdgNode::SlotReadU64 { slot, .. } => {
                last_use.insert(slot, offset);
            }
            RvsdgNode::SlotWriteU64 { slot, val, .. } => {
                last_use.insert(slot, offset);
                last_use.insert(val, offset);
            }
            _ => {}
        }
    }
    last_use.insert(ret_val, n_len);

    // Maintain 16-byte hardware stack alignment (SysV, Win64, and AAPCS64 mandate 16B SP align).
    let aligned_frame_bytes = (max_frame_end + 15) & !15;
    if aligned_frame_bytes > 4080 {
        return Err("Tier-0 immediate frame exceeds 4080-byte fast window");
    }

    match cfg.target {
        TargetArch::X86_64SysV | TargetArch::X86_64Win64 => condense_x86_64(
            nodes,
            n_start,
            ret_val,
            &last_use,
            aligned_frame_bytes,
            cfg,
        ),
        TargetArch::AArch64 => condense_aarch64(
            nodes,
            n_start,
            ret_val,
            &last_use,
            aligned_frame_bytes,
            cfg,
        ),
    }
}

// ============================================================================
// x86-64 Silicon Condenser (SysV & Win64 + `werx-abi-v1` `r10`/`r11` Capabilities)
// ============================================================================

const X64_RAX: u8 = 0;
const X64_RCX: u8 = 1;
const X64_RDX: u8 = 2;
const X64_RSP: u8 = 4;
const X64_RSI: u8 = 6;
const X64_RDI: u8 = 7;
const X64_R8: u8 = 8;
const X64_R9: u8 = 9;
const X64_R10: u8 = 10;
const X64_R11: u8 = 11;

fn condense_x86_64(
    nodes: &[RvsdgNode],
    n_start: usize,
    ret_val: ValId,
    last_use: &BTreeMap<ValId, usize>,
    aligned_frame_bytes: u32,
    cfg: CondenseConfig,
) -> Result<CondensedArtifact, &'static str> {
    let abi_args: &[u8] = match cfg.target {
        TargetArch::X86_64SysV => &[X64_RDI, X64_RSI, X64_RDX, X64_RCX, X64_R8, X64_R9],
        TargetArch::X86_64Win64 => &[X64_RCX, X64_RDX, X64_R8, X64_R9],
        TargetArch::AArch64 => unreachable!(),
    };

    let pinned_cap_regs = match cfg.lexical_cap_count {
        0 => Vec::new(),
        1 => vec![X64_R10],
        2 => vec![X64_R10, X64_R11],
        _ => vec![X64_R10], // 3+ caps pass a 64B-aligned `CapFrame` pointer in `r10`
    };

    // Scratch pool order avoids `RSP (4)` and respects `r10`/`r11` capability reservations.
    let mut free_regs: Vec<u8> = vec![
        X64_RAX, X64_R11, X64_R10, X64_R9, X64_R8, X64_RCX, X64_RDX, X64_RSI, X64_RDI,
    ]
    .into_iter()
    .filter(|r| !pinned_cap_regs.contains(r))
    .collect();

    // Pre-scan incoming scalar parameter registers so they aren't clobbered before binding.
    let mut user_param_ord = 0usize;
    let mut reserved_param_regs = Vec::new();
    for &node in nodes {
        if let RvsdgNode::RegionArg {
            index,
            is_mem_token: false,
        } = node
        {
            if cfg.hardware_frame_arg != Some(index) {
                let preg = *abi_args
                    .get(user_param_ord)
                    .ok_or("Exceeded register-passed parameter limit in Tier-0 slice")?;
                reserved_param_regs.push(preg);
                user_param_ord += 1;
            }
        }
    }
    free_regs.retain(|r| !reserved_param_regs.contains(r));

    let mut reg_of: BTreeMap<ValId, u8> = BTreeMap::new();
    let mut frame_arg_vid: Option<ValId> = None;
    let mut code = Vec::with_capacity(128);

    if aligned_frame_bytes > 0 {
        // `sub rsp, imm32`
        code.extend_from_slice(&[0x48, 0x81, 0xEC]);
        code.extend_from_slice(&aligned_frame_bytes.to_le_bytes());
    }

    let mut next_param_idx = 0usize;
    for (offset, &node) in nodes.iter().enumerate() {
        let vid = ValId((n_start + offset) as u32);
        match node {
            RvsdgNode::RegionArg {
                is_mem_token: true, ..
            } => {}
            RvsdgNode::RegionArg {
                index,
                is_mem_token: false,
            } => {
                if cfg.hardware_frame_arg == Some(index) {
                    frame_arg_vid = Some(vid);
                } else {
                    let preg = reserved_param_regs[next_param_idx];
                    next_param_idx += 1;
                    reg_of.insert(vid, preg);
                }
            }
            RvsdgNode::ConstU64(imm) => {
                let dst = free_regs.pop().ok_or("Tier-0 x86-64 register spill needed")?;
                x64_emit_mov_imm64(&mut code, dst, imm);
                reg_of.insert(vid, dst);
            }
            RvsdgNode::DemotedSlotAddr {
                frame_base,
                byte_offset,
                ..
            } => {
                let dst = free_regs.pop().ok_or("Tier-0 x86-64 register spill needed")?;
                if Some(frame_base) == frame_arg_vid {
                    x64_emit_lea_rsp_disp32(&mut code, dst, byte_offset);
                } else {
                    let base = *reg_of.get(&frame_base).ok_or("Unbound frame base")?;
                    x64_emit_lea_reg_disp32(&mut code, dst, base, byte_offset);
                }
                reg_of.insert(vid, dst);
            }
            RvsdgNode::SlotProject {
                base_slot,
                byte_offset,
            } => {
                let base = *reg_of.get(&base_slot).ok_or("Unbound base slot")?;
                let dst = free_regs.pop().ok_or("Tier-0 x86-64 register spill needed")?;
                x64_emit_lea_reg_disp32(&mut code, dst, base, byte_offset);
                reg_of.insert(vid, dst);
            }
            RvsdgNode::SlotWriteU64 { slot, val, .. } => {
                let addr = *reg_of.get(&slot).ok_or("Unbound write slot")?;
                let vreg = *reg_of.get(&val).ok_or("Unbound write value")?;
                x64_emit_store_u64(&mut code, addr, vreg);
            }
            RvsdgNode::SlotReadU64 { slot, .. } => {
                let addr = *reg_of.get(&slot).ok_or("Unbound read slot")?;
                let dst = free_regs.pop().ok_or("Tier-0 x86-64 register spill needed")?;
                x64_emit_load_u64(&mut code, dst, addr);
                reg_of.insert(vid, dst);
            }
            RvsdgNode::Binary { op, lhs, rhs } => {
                let lreg = *reg_of.get(&lhs).ok_or("Unbound binary lhs")?;
                let rreg = *reg_of.get(&rhs).ok_or("Unbound binary rhs")?;
                let dst = free_regs.pop().ok_or("Tier-0 x86-64 register spill needed")?;
                match op {
                    ArithOp::AddCheckedU64 | ArithOp::AddWrapU64 => {
                        x64_emit_mov_reg(&mut code, dst, lreg);
                        x64_emit_alu_rr(&mut code, 0x01, dst, rreg);
                    }
                    ArithOp::SubWrapU64 => {
                        x64_emit_mov_reg(&mut code, dst, lreg);
                        x64_emit_alu_rr(&mut code, 0x29, dst, rreg);
                    }
                    ArithOp::BitAndU64 => {
                        x64_emit_mov_reg(&mut code, dst, lreg);
                        x64_emit_alu_rr(&mut code, 0x21, dst, rreg);
                    }
                    ArithOp::EqU64 => {
                        x64_emit_mov_imm64(&mut code, dst, 0);
                        x64_emit_alu_rr(&mut code, 0x39, lreg, rreg); // cmp lreg, rreg
                        code.extend_from_slice(&[
                            0x40 | ((dst >> 3) & 1),
                            0x0F,
                            0x94,
                            0xC0 | (dst & 7),
                        ]);
                    }
                    ArithOp::ShlCheckedU64 => {
                        return Err("Variable shift lowering reserved for Tier-1 emitter");
                    }
                }
                reg_of.insert(vid, dst);
            }
            RvsdgNode::Gamma { .. } | RvsdgNode::Theta { .. } => {
                return Err("Structured Gamma/Theta branch lowering scheduled for Tier-1");
            }
        }

        // Recycle any register whose SSA value reached its final use at `offset` (except `ret_val`).
        let expired: Vec<ValId> = reg_of
            .keys()
            .copied()
            .filter(|&k| k != ret_val && last_use.get(&k).copied().unwrap_or(0) <= offset)
            .collect();
        for dead in expired {
            if let Some(r) = reg_of.remove(&dead) {
                if !free_regs.contains(&r) {
                    free_regs.push(r);
                }
            }
        }
    }

    let final_reg = *reg_of.get(&ret_val).ok_or("Return value has no register")?;
    x64_emit_mov_reg(&mut code, X64_RAX, final_reg);

    if aligned_frame_bytes > 0 {
        // `add rsp, imm32`
        code.extend_from_slice(&[0x48, 0x81, 0xC4]);
        code.extend_from_slice(&aligned_frame_bytes.to_le_bytes());
    }
    code.push(0xC3); // `ret`

    Ok(CondensedArtifact {
        target: cfg.target,
        code_bytes: code,
        aligned_frame_bytes,
        pinned_cap_regs,
    })
}

#[inline]
fn x64_rex_w(reg: u8, rm: u8) -> u8 {
    0x48 | (((reg >> 3) & 1) << 2) | ((rm >> 3) & 1)
}

fn x64_emit_mov_reg(code: &mut Vec<u8>, dst: u8, src: u8) {
    if dst != src {
        code.extend_from_slice(&[
            x64_rex_w(src, dst),
            0x89,
            0xC0 | ((src & 7) << 3) | (dst & 7),
        ]);
    }
}

fn x64_emit_mov_imm64(code: &mut Vec<u8>, dst: u8, imm: u64) {
    code.extend_from_slice(&[x64_rex_w(0, dst), 0xB8 | (dst & 7)]);
    code.extend_from_slice(&imm.to_le_bytes());
}

fn x64_emit_lea_rsp_disp32(code: &mut Vec<u8>, dst: u8, disp: u32) {
    code.extend_from_slice(&[
        x64_rex_w(dst, X64_RSP),
        0x8D,
        0x84 | ((dst & 7) << 3),
        0x24,
    ]);
    code.extend_from_slice(&disp.to_le_bytes());
}

fn x64_emit_lea_reg_disp32(code: &mut Vec<u8>, dst: u8, base: u8, disp: u32) {
    code.extend_from_slice(&[
        x64_rex_w(dst, base),
        0x8D,
        0x80 | ((dst & 7) << 3) | (base & 7),
    ]);
    code.extend_from_slice(&disp.to_le_bytes());
}

fn x64_emit_load_u64(code: &mut Vec<u8>, dst: u8, addr: u8) {
    code.extend_from_slice(&[
        x64_rex_w(dst, addr),
        0x8B,
        0x80 | ((dst & 7) << 3) | (addr & 7),
        0,
        0,
        0,
        0,
    ]);
}

fn x64_emit_store_u64(code: &mut Vec<u8>, addr: u8, val: u8) {
    code.extend_from_slice(&[
        x64_rex_w(val, addr),
        0x89,
        0x80 | ((val & 7) << 3) | (addr & 7),
        0,
        0,
        0,
        0,
    ]);
}

fn x64_emit_alu_rr(code: &mut Vec<u8>, opcode: u8, dst_rm: u8, src_reg: u8) {
    code.extend_from_slice(&[
        x64_rex_w(src_reg, dst_rm),
        opcode,
        0xC0 | ((src_reg & 7) << 3) | (dst_rm & 7),
    ]);
}

// ============================================================================
// AArch64 (ARM64) Silicon Condenser (AAPCS64 + `werx-abi-v1` `x15`/`x14` Capabilities)
// ============================================================================

fn condense_aarch64(
    nodes: &[RvsdgNode],
    n_start: usize,
    ret_val: ValId,
    last_use: &BTreeMap<ValId, usize>,
    aligned_frame_bytes: u32,
    cfg: CondenseConfig,
) -> Result<CondensedArtifact, &'static str> {
    let pinned_cap_regs = match cfg.lexical_cap_count {
        0 => Vec::new(),
        1 => vec![15],
        2 => vec![15, 14],
        _ => vec![15],
    };

    let mut free_regs: Vec<u8> = (0u8..=15u8)
        .rev()
        .filter(|r| !pinned_cap_regs.contains(r))
        .collect();

    let mut user_param_ord = 0u8;
    let mut reserved_param_regs = Vec::new();
    for &node in nodes {
        if let RvsdgNode::RegionArg {
            index,
            is_mem_token: false,
        } = node
        {
            if cfg.hardware_frame_arg != Some(index) {
                if user_param_ord >= 8 {
                    return Err("Exceeded AAPCS64 x0..x7 argument window in Tier-0 slice");
                }
                reserved_param_regs.push(user_param_ord);
                user_param_ord += 1;
            }
        }
    }
    free_regs.retain(|r| !reserved_param_regs.contains(r));

    let mut reg_of: BTreeMap<ValId, u8> = BTreeMap::new();
    let mut frame_arg_vid: Option<ValId> = None;
    let mut code = Vec::with_capacity(128);

    if aligned_frame_bytes > 0 {
        // `sub sp, sp, #imm12`
        arm64_push(&mut code, 0xD100_03FF | ((aligned_frame_bytes & 0xFFF) << 10));
    }

    let mut next_param_idx = 0usize;
    for (offset, &node) in nodes.iter().enumerate() {
        let vid = ValId((n_start + offset) as u32);
        match node {
            RvsdgNode::RegionArg {
                is_mem_token: true, ..
            } => {}
            RvsdgNode::RegionArg {
                index,
                is_mem_token: false,
            } => {
                if cfg.hardware_frame_arg == Some(index) {
                    frame_arg_vid = Some(vid);
                } else {
                    let preg = reserved_param_regs[next_param_idx];
                    next_param_idx += 1;
                    reg_of.insert(vid, preg);
                }
            }
            RvsdgNode::ConstU64(imm) => {
                let dst = free_regs.pop().ok_or("Tier-0 AArch64 register spill needed")?;
                arm64_emit_mov_imm64(&mut code, dst, imm);
                reg_of.insert(vid, dst);
            }
            RvsdgNode::DemotedSlotAddr {
                frame_base,
                byte_offset,
                ..
            } => {
                let dst = free_regs.pop().ok_or("Tier-0 AArch64 register spill needed")?;
                let base_reg = if Some(frame_base) == frame_arg_vid {
                    31u8 // SP
                } else {
                    *reg_of.get(&frame_base).ok_or("Unbound frame base")?
                };
                // `add x_dst, base_or_sp, #imm12`
                arm64_push(
                    &mut code,
                    0x9100_0000
                        | ((byte_offset & 0xFFF) << 10)
                        | (u32::from(base_reg & 0x1F) << 5)
                        | u32::from(dst & 0x1F),
                );
                reg_of.insert(vid, dst);
            }
            RvsdgNode::SlotProject {
                base_slot,
                byte_offset,
            } => {
                let base = *reg_of.get(&base_slot).ok_or("Unbound base slot")?;
                let dst = free_regs.pop().ok_or("Tier-0 AArch64 register spill needed")?;
                arm64_push(
                    &mut code,
                    0x9100_0000
                        | ((byte_offset & 0xFFF) << 10)
                        | (u32::from(base & 0x1F) << 5)
                        | u32::from(dst & 0x1F),
                );
                reg_of.insert(vid, dst);
            }
            RvsdgNode::SlotWriteU64 { slot, val, .. } => {
                let addr = *reg_of.get(&slot).ok_or("Unbound write slot")?;
                let vreg = *reg_of.get(&val).ok_or("Unbound write value")?;
                // `str x_val, [x_addr, #0]`
                arm64_push(
                    &mut code,
                    0xF900_0000 | (u32::from(addr & 0x1F) << 5) | u32::from(vreg & 0x1F),
                );
            }
            RvsdgNode::SlotReadU64 { slot, .. } => {
                let addr = *reg_of.get(&slot).ok_or("Unbound read slot")?;
                let dst = free_regs.pop().ok_or("Tier-0 AArch64 register spill needed")?;
                // `ldr x_dst, [x_addr, #0]`
                arm64_push(
                    &mut code,
                    0xF940_0000 | (u32::from(addr & 0x1F) << 5) | u32::from(dst & 0x1F),
                );
                reg_of.insert(vid, dst);
            }
            RvsdgNode::Binary { op, lhs, rhs } => {
                let lreg = *reg_of.get(&lhs).ok_or("Unbound binary lhs")?;
                let rreg = *reg_of.get(&rhs).ok_or("Unbound binary rhs")?;
                let dst = free_regs.pop().ok_or("Tier-0 AArch64 register spill needed")?;
                match op {
                    ArithOp::AddCheckedU64 | ArithOp::AddWrapU64 => {
                        arm64_push(&mut code, arm64_rrr(0x8B00_0000, dst, lreg, rreg));
                    }
                    ArithOp::SubWrapU64 => {
                        arm64_push(&mut code, arm64_rrr(0xCB00_0000, dst, lreg, rreg));
                    }
                    ArithOp::BitAndU64 => {
                        arm64_push(&mut code, arm64_rrr(0x8A00_0000, dst, lreg, rreg));
                    }
                    ArithOp::EqU64 => {
                        // `subs xzr, x_lhs, x_rhs` (`cmp`) + `csinc x_dst, xzr, xzr, ne` (`cset eq`)
                        arm64_push(&mut code, arm64_rrr(0xEB00_0000, 31, lreg, rreg));
                        arm64_push(&mut code, 0x9A9F_17E0 | u32::from(dst & 0x1F));
                    }
                    ArithOp::ShlCheckedU64 => {
                        return Err("Variable shift lowering reserved for Tier-1 emitter");
                    }
                }
                reg_of.insert(vid, dst);
            }
            RvsdgNode::Gamma { .. } | RvsdgNode::Theta { .. } => {
                return Err("Structured Gamma/Theta branch lowering scheduled for Tier-1");
            }
        }

        let expired: Vec<ValId> = reg_of
            .keys()
            .copied()
            .filter(|&k| k != ret_val && last_use.get(&k).copied().unwrap_or(0) <= offset)
            .collect();
        for dead in expired {
            if let Some(r) = reg_of.remove(&dead) {
                if !free_regs.contains(&r) {
                    free_regs.push(r);
                }
            }
        }
    }

    let final_reg = *reg_of.get(&ret_val).ok_or("Return value has no register")?;
    if final_reg != 0 {
        // `orr x0, xzr, x_final` (`mov x0, x_final`)
        arm64_push(&mut code, 0xAA00_03E0 | (u32::from(final_reg & 0x1F) << 16));
    }

    if aligned_frame_bytes > 0 {
        // `add sp, sp, #imm12`
        arm64_push(&mut code, 0x9100_03FF | ((aligned_frame_bytes & 0xFFF) << 10));
    }
    arm64_push(&mut code, 0xD65F_03C0); // `ret`

    Ok(CondensedArtifact {
        target: TargetArch::AArch64,
        code_bytes: code,
        aligned_frame_bytes,
        pinned_cap_regs,
    })
}

#[inline]
fn arm64_push(code: &mut Vec<u8>, inst: u32) {
    code.extend_from_slice(&inst.to_le_bytes());
}

#[inline]
fn arm64_rrr(base: u32, rd: u8, rn: u8, rm: u8) -> u32 {
    base | (u32::from(rm & 0x1F) << 16) | (u32::from(rn & 0x1F) << 5) | u32::from(rd & 0x1F)
}

fn arm64_emit_mov_imm64(code: &mut Vec<u8>, dst: u8, imm: u64) {
    let d = u32::from(dst & 0x1F);
    let w0 = (imm & 0xFFFF) as u32;
    arm64_push(code, 0xD280_0000 | (w0 << 5) | d); // `movz x_dst, #w0`
    for hw in 1u32..4u32 {
        let chunk = ((imm >> (hw * 16)) & 0xFFFF) as u32;
        if chunk != 0 {
            arm64_push(code, 0xF280_0000 | (hw << 21) | (chunk << 5) | d); // `movk`
        }
    }
}

// ============================================================================
// Safe `#![forbid(unsafe_code)]` Machine-Code Decoder & Architectural Verifier
// ============================================================================

/// Decodes and executes raw x86-64 or AArch64 machine-code bytes inside an isolated virtual
/// register + 4 KiB stack machine to verify emitted binaries without `unsafe` `mmap` calls.
pub fn simulate_condensed_u64(
    artifact: &CondensedArtifact,
    args: &[u64],
) -> Result<u64, &'static str> {
    match artifact.target {
        TargetArch::X86_64SysV | TargetArch::X86_64Win64 => simulate_x86_64(artifact, args),
        TargetArch::AArch64 => simulate_aarch64(artifact, args),
    }
}

fn simulate_x86_64(artifact: &CondensedArtifact, args: &[u64]) -> Result<u64, &'static str> {
    let mut regs = [0u64; 16];
    let mut stack = vec![0u8; 4096];
    let initial_rsp = 4096u64;
    regs[X64_RSP as usize] = initial_rsp;

    let abi_regs: &[u8] = match artifact.target {
        TargetArch::X86_64SysV => &[X64_RDI, X64_RSI, X64_RDX, X64_RCX, X64_R8, X64_R9],
        TargetArch::X86_64Win64 => &[X64_RCX, X64_RDX, X64_R8, X64_R9],
        TargetArch::AArch64 => unreachable!(),
    };
    for (i, &val) in args.iter().enumerate() {
        let r = *abi_regs.get(i).ok_or("Too many simulator args")?;
        regs[r as usize] = val;
    }

    let bytes = &artifact.code_bytes;
    let mut pc = 0usize;
    let mut zf = false;

    while pc < bytes.len() {
        let b0 = bytes[pc];
        if b0 == 0xC3 {
            if regs[X64_RSP as usize] != initial_rsp {
                return Err("x86-64 stack pointer imbalanced at RET");
            }
            return Ok(regs[X64_RAX as usize]);
        }

        if (0x40..=0x4F).contains(&b0) {
            let rex_r = ((b0 >> 2) & 1) << 3;
            let rex_b = (b0 & 1) << 3;
            let op = *bytes.get(pc + 1).ok_or("Truncated x86-64 opcode")?;

            if op == 0x0F {
                let op2 = *bytes.get(pc + 2).ok_or("Truncated 0F opcode")?;
                let modrm = *bytes.get(pc + 3).ok_or("Truncated 0F modrm")?;
                if op2 == 0x94 {
                    let dst = (rex_b | (modrm & 7)) as usize;
                    regs[dst] = (regs[dst] & !0xFF) | u64::from(zf);
                    pc += 4;
                    continue;
                }
                return Err("Unsupported 0F instruction in Tier-0 simulator");
            }

            if (0xB8..=0xBF).contains(&op) {
                let dst = (rex_b | (op - 0xB8)) as usize;
                let mut buf = [0u8; 8];
                buf.copy_from_slice(bytes.get(pc + 2..pc + 10).ok_or("Truncated imm64")?);
                regs[dst] = u64::from_le_bytes(buf);
                pc += 10;
                continue;
            }

            let modrm = *bytes.get(pc + 2).ok_or("Truncated ModR/M")?;
            let mode = modrm >> 6;
            let reg = (rex_r | ((modrm >> 3) & 7)) as usize;
            let rm = (rex_b | (modrm & 7)) as usize;

            match (op, mode) {
                (0x81, 0b11) => {
                    let mut buf = [0u8; 4];
                    buf.copy_from_slice(bytes.get(pc + 3..pc + 7).ok_or("Truncated imm32")?);
                    let imm = u64::from(u32::from_le_bytes(buf));
                    match (modrm >> 3) & 7 {
                        5 => regs[rm] = regs[rm].wrapping_sub(imm),
                        0 => regs[rm] = regs[rm].wrapping_add(imm),
                        _ => return Err("Unsupported 0x81 sub-opcode"),
                    }
                    pc += 7;
                }
                (0x89, 0b11) => {
                    regs[rm] = regs[reg];
                    pc += 3;
                }
                (0x01, 0b11) => {
                    regs[rm] = regs[rm].wrapping_add(regs[reg]);
                    pc += 3;
                }
                (0x29, 0b11) => {
                    regs[rm] = regs[rm].wrapping_sub(regs[reg]);
                    pc += 3;
                }
                (0x21, 0b11) => {
                    regs[rm] &= regs[reg];
                    pc += 3;
                }
                (0x39, 0b11) => {
                    zf = regs[rm] == regs[reg];
                    pc += 3;
                }
                (0x8D, 0b10) if (modrm & 7) == 4 && bytes.get(pc + 3) == Some(&0x24) => {
                    let mut buf = [0u8; 4];
                    buf.copy_from_slice(bytes.get(pc + 4..pc + 8).ok_or("Truncated disp32")?);
                    let disp = u64::from(u32::from_le_bytes(buf));
                    regs[reg] = regs[X64_RSP as usize].wrapping_add(disp);
                    pc += 8;
                }
                (0x8D, 0b10) => {
                    let mut buf = [0u8; 4];
                    buf.copy_from_slice(bytes.get(pc + 3..pc + 7).ok_or("Truncated disp32")?);
                    let disp = i64::from(i32::from_le_bytes(buf)) as u64;
                    regs[reg] = regs[rm].wrapping_add(disp);
                    pc += 7;
                }
                (0x89, 0b10) => {
                    let mut buf = [0u8; 4];
                    buf.copy_from_slice(bytes.get(pc + 3..pc + 7).ok_or("Truncated disp32")?);
                    let disp = i64::from(i32::from_le_bytes(buf)) as u64;
                    let addr = regs[rm].wrapping_add(disp) as usize;
                    stack
                        .get_mut(addr..addr + 8)
                        .ok_or("x86-64 store out of virtual stack bounds")?
                        .copy_from_slice(&regs[reg].to_le_bytes());
                    pc += 7;
                }
                (0x8B, 0b10) => {
                    let mut buf = [0u8; 4];
                    buf.copy_from_slice(bytes.get(pc + 3..pc + 7).ok_or("Truncated disp32")?);
                    let disp = i64::from(i32::from_le_bytes(buf)) as u64;
                    let addr = regs[rm].wrapping_add(disp) as usize;
                    let mut vbuf = [0u8; 8];
                    vbuf.copy_from_slice(
                        stack
                            .get(addr..addr + 8)
                            .ok_or("x86-64 load out of virtual stack bounds")?,
                    );
                    regs[reg] = u64::from_le_bytes(vbuf);
                    pc += 7;
                }
                _ => return Err("Unsupported x86-64 opcode/modrm in simulator"),
            }
        } else {
            return Err("Unexpected unprefixed byte in Tier-0 x86-64 stream");
        }
    }
    Err("Missing RET terminator in x86-64 stream")
}

fn simulate_aarch64(artifact: &CondensedArtifact, args: &[u64]) -> Result<u64, &'static str> {
    if !artifact.code_bytes.len().is_multiple_of(4) {
        return Err("AArch64 instruction stream is not 4-byte aligned");
    }
    let mut x = [0u64; 31];
    let mut sp = 4096u64;
    let initial_sp = sp;
    let mut stack = vec![0u8; 4096];
    let mut z_flag = false;

    for (i, &v) in args.iter().enumerate() {
        if i >= 8 {
            return Err("Too many AArch64 simulator args");
        }
        x[i] = v;
    }

    let read_xzr = |regs: &[u64; 31], idx: u32| -> u64 {
        if idx == 31 {
            0
        } else {
            regs[idx as usize]
        }
    };

    for chunk in artifact.code_bytes.chunks_exact(4) {
        let mut arr = [0u8; 4];
        arr.copy_from_slice(chunk);
        let inst = u32::from_le_bytes(arr);

        if inst == 0xD65F_03C0 {
            if sp != initial_sp {
                return Err("AArch64 SP imbalanced at RET");
            }
            return Ok(x[0]);
        }

        let rd = inst & 0x1F;
        let rn = (inst >> 5) & 0x1F;
        let rm = (inst >> 16) & 0x1F;

        if (inst & 0xFFC0_0000) == 0xD100_0000 {
            // `sub rd/sp, rn/sp, #imm12`
            let imm12 = u64::from((inst >> 10) & 0xFFF);
            let base = if rn == 31 { sp } else { x[rn as usize] };
            let val = base.wrapping_sub(imm12);
            if rd == 31 {
                sp = val;
            } else {
                x[rd as usize] = val;
            }
        } else if (inst & 0xFFC0_0000) == 0x9100_0000 {
            // `add rd/sp, rn/sp, #imm12`
            let imm12 = u64::from((inst >> 10) & 0xFFF);
            let base = if rn == 31 { sp } else { x[rn as usize] };
            let val = base.wrapping_add(imm12);
            if rd == 31 {
                sp = val;
            } else {
                x[rd as usize] = val;
            }
        } else if (inst & 0xFF80_0000) == 0xD280_0000 {
            // `movz`
            let hw = ((inst >> 21) & 3) * 16;
            let imm16 = u64::from((inst >> 5) & 0xFFFF);
            if rd < 31 {
                x[rd as usize] = imm16 << hw;
            }
        } else if (inst & 0xFF80_0000) == 0xF280_0000 {
            // `movk`
            let hw = ((inst >> 21) & 3) * 16;
            let imm16 = u64::from((inst >> 5) & 0xFFFF);
            if rd < 31 {
                x[rd as usize] = (x[rd as usize] & !(0xFFFFu64 << hw)) | (imm16 << hw);
            }
        } else if (inst & 0xFFE0_FC00) == 0xAA00_0000 {
            // `orr` (`mov`)
            if rd < 31 {
                x[rd as usize] = read_xzr(&x, rn) | read_xzr(&x, rm);
            }
        } else if (inst & 0xFFE0_FC00) == 0x8B00_0000 {
            if rd < 31 {
                x[rd as usize] = read_xzr(&x, rn).wrapping_add(read_xzr(&x, rm));
            }
        } else if (inst & 0xFFE0_FC00) == 0xCB00_0000 {
            if rd < 31 {
                x[rd as usize] = read_xzr(&x, rn).wrapping_sub(read_xzr(&x, rm));
            }
        } else if (inst & 0xFFE0_FC00) == 0x8A00_0000 {
            if rd < 31 {
                x[rd as usize] = read_xzr(&x, rn) & read_xzr(&x, rm);
            }
        } else if (inst & 0xFFE0_FC00) == 0xEB00_0000 {
            let res = read_xzr(&x, rn).wrapping_sub(read_xzr(&x, rm));
            z_flag = res == 0;
            if rd < 31 {
                x[rd as usize] = res;
            }
        } else if (inst & 0xFFFF_FFE0) == 0x9A9F_17E0 {
            // `cset rd, eq` (`csinc rd, xzr, xzr, ne`)
            if rd < 31 {
                x[rd as usize] = u64::from(z_flag);
            }
        } else if (inst & 0xFFC0_0000) == 0xF900_0000 {
            // `str x_rt, [x_rn, #uimm]`
            let uimm = u64::from((inst >> 10) & 0xFFF) * 8;
            let base = if rn == 31 { sp } else { x[rn as usize] };
            let addr = base.wrapping_add(uimm) as usize;
            let val = read_xzr(&x, rd);
            stack
                .get_mut(addr..addr + 8)
                .ok_or("AArch64 STR out of virtual stack bounds")?
                .copy_from_slice(&val.to_le_bytes());
        } else if (inst & 0xFFC0_0000) == 0xF940_0000 {
            // `ldr x_rt, [x_rn, #uimm]`
            let uimm = u64::from((inst >> 10) & 0xFFF) * 8;
            let base = if rn == 31 { sp } else { x[rn as usize] };
            let addr = base.wrapping_add(uimm) as usize;
            let mut vbuf = [0u8; 8];
            vbuf.copy_from_slice(
                stack
                    .get(addr..addr + 8)
                    .ok_or("AArch64 LDR out of virtual stack bounds")?,
            );
            if rd < 31 {
                x[rd as usize] = u64::from_le_bytes(vbuf);
            }
        } else {
            return Err("Unsupported AArch64 instruction word in simulator");
        }
    }
    Err("Missing RET terminator in AArch64 stream")
}

#[cfg(test)]
mod tests {
    use super::*;
    use werx_rvsdg::lower_unmodified_rust_fn;

    #[test]
    fn end_to_end_unmodified_rust_box_fn_condenses_to_x86_64_and_aarch64_machine_code() {
        let rust_src = r#"
            fn affine_energy(a: u64, b: u64) -> u64 {
                let b1 = Box(a + b);
                let b2 = Box(*b1 - 5);
                return *b2 + 100;
            }
        "#;
        let mut rvsdg = PlacementRvsdgStore::new();
        let lowered = lower_unmodified_rust_fn(rust_src, &mut rvsdg).expect("RVSDG lowers cleanly");
        assert_eq!(lowered.demoted_box_count, 2); // Two `Box` allocations demoted to 16B stack!

        let x64_sysv = condense_region_tier0(
            &rvsdg,
            lowered.region,
            CondenseConfig::default_for(TargetArch::X86_64SysV),
        )
        .expect("x86-64 SysV condenses");
        let x64_win = condense_region_tier0(
            &rvsdg,
            lowered.region,
            CondenseConfig::default_for(TargetArch::X86_64Win64),
        )
        .expect("x86-64 Win64 condenses");
        let arm64 = condense_region_tier0(
            &rvsdg,
            lowered.region,
            CondenseConfig::default_for(TargetArch::AArch64),
        )
        .expect("AArch64 condenses");

        assert_eq!(x64_sysv.aligned_frame_bytes, 16);
        assert_eq!(arm64.aligned_frame_bytes, 16);
        assert!(arm64.code_bytes.len().is_multiple_of(4));

        // Differential silicon simulation across all 3 target ABIs!
        for &(a, b) in &[(10u64, 25u64), (1_000, 2_500), (7, 0)] {
            let expected = (a + b) - 5 + 100;
            assert_eq!(
                simulate_condensed_u64(&x64_sysv, &[a, b]).expect("x64 SysV runs"),
                expected
            );
            assert_eq!(
                simulate_condensed_u64(&x64_win, &[a, b]).expect("x64 Win64 runs"),
                expected
            );
            assert_eq!(
                simulate_condensed_u64(&arm64, &[a, b]).expect("AArch64 runs"),
                expected
            );
        }
    }

    #[test]
    fn respects_werx_abi_v1_lexical_capability_register_pinning_and_eq_comparison() {
        let rust_src = r#"
            fn is_sum_forty_two(x: u64, y: u64) -> u64 {
                return (x + y) == 42;
            }
        "#;
        let mut rvsdg = PlacementRvsdgStore::new();
        let lowered = lower_unmodified_rust_fn(rust_src, &mut rvsdg).expect("lowers");
        assert_eq!(lowered.demoted_box_count, 0);

        let x64_caps = condense_region_tier0(
            &rvsdg,
            lowered.region,
            CondenseConfig {
                target: TargetArch::X86_64SysV,
                hardware_frame_arg: Some(1),
                lexical_cap_count: 2,
            },
        )
        .expect("x86-64 with 2 `using` caps");
        assert_eq!(x64_caps.pinned_cap_regs, vec![10, 11]); // `r10`, `r11`
        assert_eq!(x64_caps.aligned_frame_bytes, 0); // Zero stack frame prologue emitted!

        let arm64_caps = condense_region_tier0(
            &rvsdg,
            lowered.region,
            CondenseConfig {
                target: TargetArch::AArch64,
                hardware_frame_arg: Some(1),
                lexical_cap_count: 2,
            },
        )
        .expect("AArch64 with 2 `using` caps");
        assert_eq!(arm64_caps.pinned_cap_regs, vec![15, 14]); // `x15`, `x14`

        assert_eq!(simulate_condensed_u64(&x64_caps, &[19, 23]), Ok(1));
        assert_eq!(simulate_condensed_u64(&arm64_caps, &[19, 23]), Ok(1));
        assert_eq!(simulate_condensed_u64(&x64_caps, &[19, 24]), Ok(0));
        assert_eq!(simulate_condensed_u64(&arm64_caps, &[19, 24]), Ok(0));
    }
}
