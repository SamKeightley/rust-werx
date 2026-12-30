// SPDX-License-Identifier: MIT OR Apache-2.0

//! Unified `cargo-werx` end-to-end orchestration pipeline wiring all 10 `werx` compiler crates:
//! SoA lex/parse -> Phase-2 `WorkspaceEnv` BCAST freeze -> PCE elaboration + O(N) kernel verify
//! -> Placement-RVSDG (`S0` demotion + `S2` Perceus reuse + `Gamma`/`Theta`) -> native x86-64 /
//! AArch64 condensation -> direct PE32+/ELF64 synthesis + `.rsk` Dekker capsule export.

#![forbid(unsafe_code)]

use werx_bcast::{compile_fn_to_rsk_entry, RskCapsule};
use werx_codegen::{condense_region_tier0, simulate_condensed_u64, CondenseConfig, TargetArch};
use werx_elaborate::{Elaborator, PceUnit};
use werx_lexer::{lex_source, SymbolId, SymbolInterner};
use werx_linker::{
    synthesize_elf64_executable, synthesize_pe32_plus_executable, verify_elf64_image,
    verify_pe32_plus_image, BinaryFormat, LinkedExecutable, SymbolFunction,
};
use werx_rvsdg::{lower_unmodified_rust_fn, LoweringReport, PlacementRvsdgStore};
use werx_syntax_soa::{NodeKind, SoaParser};
use werx_workspace::{CrateSourceUnit, WorkspaceEnv};

/// Output bundle from a single end-to-end `cargo-werx` compilation pass.
#[derive(Clone, Debug)]
pub struct WerxBuildOutput {
    pub workspace_env: WorkspaceEnv,
    pub pce_units: Vec<(String, PceUnit)>,
    pub lowering_reports: Vec<(String, LoweringReport)>,
    pub executable: LinkedExecutable,
    pub rsk_capsule: RskCapsule,
    pub rsk_bytes: Vec<u8>,
}

/// Compiles a single-crate unmodified Rust source module end-to-end into a verified native
/// PE32+ (Windows `.exe`) or ELF64 (Linux) executable plus a Dekker `.rsk` binary capsule.
pub fn compile_crate_end_to_end(
    crate_name: &str,
    src: &str,
    entry_symbol: &str,
    target: TargetArch,
) -> Result<WerxBuildOutput, String> {
    // 1. Freeze Phase-2 `WorkspaceEnv` headers and 128-bit BCAST digests
    let workspace_env = WorkspaceEnv::freeze_workspace(&[CrateSourceUnit {
        crate_name,
        source: src,
        dependencies: &[],
    }])
    .map_err(|e| format!("Phase-2 WorkspaceEnv freeze failed: {e}"))?;

    // 2. Discover top-level `fn` spans in `FlatSyntaxStore`
    let mut syms = SymbolInterner::new();
    let tokens = lex_source(src, &mut syms);
    let mut parser = SoaParser::new(&tokens);
    let root = parser
        .parse_module_items()
        .map_err(|e| format!("SoA module parse error: {}", e.message))?;

    let r_idx = root.0 as usize;
    let list_start = parser.store.lhs[r_idx] as usize;
    let list_len = parser.store.rhs[r_idx] as usize;

    let mut pce_units = Vec::new();
    let mut lowering_reports = Vec::new();
    let mut symbol_functions = Vec::new();
    let mut rsk_exports = Vec::new();

    for i in 0..list_len {
        let item_id = parser.store.node_lists[list_start + i];
        let idx = item_id.0 as usize;
        if parser.store.kinds[idx] != NodeKind::FnDef {
            continue;
        }
        let fn_name = syms
            .resolve(SymbolId(parser.store.lhs[idx]))
            .ok_or_else(|| "Missing function symbol name".to_owned())?
            .to_owned();
        let span = parser.store.spans[idx];
        let fn_src = &src[span.start as usize..span.end as usize];

        // 3. Elaborate & run O(N) `werx-pce-kernel` verification gate
        let pce = Elaborator::new()
            .elaborate_and_verify_fn(fn_src, &[])
            .map_err(|err| format!("PCE kernel verification failed on `{fn_name}`: {err:?}"))?;
        pce_units.push((fn_name.clone(), pce));

        // 4. Lower into Placement-RVSDG (`S0` demotion + `S2` Perceus slot reuse + `Gamma`)
        let mut rvsdg = PlacementRvsdgStore::new();
        let report = lower_unmodified_rust_fn(fn_src, &mut rvsdg)
            .map_err(|e| format!("Placement-RVSDG lowering failed on `{fn_name}`: {e}"))?;
        lowering_reports.push((fn_name.clone(), report));

        // 5. Emit ULSC `.rsk` semantic capsule entry (`Bcast128` syntax + RVSDG digests)
        let mut rsk_ir = PlacementRvsdgStore::new();
        let rsk_entry = compile_fn_to_rsk_entry(&fn_name, fn_src, &mut rsk_ir)
            .map_err(|e| format!("ULSC .rsk BCAST export failed on `{fn_name}`: {e}"))?;
        rsk_exports.push(rsk_entry);

        // 6. Condense directly to native x86-64 or AArch64 machine-code bytes
        let artifact =
            condense_region_tier0(&rvsdg, report.region, CondenseConfig::default_for(target))
                .map_err(|e| format!("Tier-0 silicon condensation failed on `{fn_name}`: {e}"))?;

        symbol_functions.push(SymbolFunction {
            name: fn_name,
            artifact,
            hot_patch_slack: 128,
        });
    }

    // 7. Synthesize direct PE32+ (Windows) or ELF64 (Linux) executable image + structural verify
    let executable = match target {
        TargetArch::X86_64Win64 => {
            let exe = synthesize_pe32_plus_executable(target, &symbol_functions, entry_symbol)
                .map_err(|e| format!("PE32+ synthesis error: {e}"))?;
            verify_pe32_plus_image(&exe.image_bytes)
                .map_err(|e| format!("PE32+ structural verification error: {e}"))?;
            exe
        }
        TargetArch::X86_64SysV | TargetArch::AArch64 => {
            let exe = synthesize_elf64_executable(target, &symbol_functions, entry_symbol)
                .map_err(|e| format!("ELF64 synthesis error: {e}"))?;
            verify_elf64_image(&exe.image_bytes)
                .map_err(|e| format!("ELF64 structural verification error: {e}"))?;
            exe
        }
    };

    let rsk_capsule = RskCapsule {
        crate_name: crate_name.to_owned(),
        exports: rsk_exports,
    };
    let rsk_bytes = rsk_capsule.encode_canonical();

    Ok(WerxBuildOutput {
        workspace_env,
        pce_units,
        lowering_reports,
        executable,
        rsk_capsule,
        rsk_bytes,
    })
}

/// Runs the built-in self-verifying compilation & silicon simulation check (`cargo-werx --self-check`).
pub fn run_self_check() -> Result<String, String> {
    let demo_src = r#"
        pub struct FrameStats {
            pub ticks: u64,
        }

        pub fn main() -> u64 {
            let b1 = Box(10 + 12);
            let b2 = Box(*b1 + 20);
            if *b2 == 42 {
                let win = Box(*b2 + 58);
                return *win;
            } else {
                return 0;
            }
        }
    "#;

    let mut summary = String::new();
    for (label, target) in [
        ("x86_64-pc-windows-msvc (PE32+)", TargetArch::X86_64Win64),
        ("x86_64-unknown-linux-gnu (ELF64)", TargetArch::X86_64SysV),
        ("aarch64-unknown-linux-gnu (ELF64)", TargetArch::AArch64),
    ] {
        let out = compile_crate_end_to_end("werx_demo", demo_src, "main", target)?;
        let slot = out.executable.slots["main"];
        let extracted = werx_codegen::CondensedArtifact {
            target,
            code_bytes: out.executable.image_bytes
                [slot.body_file_offset..slot.body_file_offset + slot.active_len]
                .to_vec(),
            aligned_frame_bytes: 16,
            pinned_cap_regs: Vec::new(),
        };
        let exit_val = simulate_condensed_u64(&extracted, &[])
            .map_err(|e| format!("Silicon verifier failed on {label}: {e}"))?;
        if exit_val != 100 {
            return Err(format!("Expected exit value 100 on {label}, got {exit_val}"));
        }
        let fmt_tag = match out.executable.format {
            BinaryFormat::Pe32Plus => "PE32+",
            BinaryFormat::Elf64 => "ELF64",
        };
        let rep = out.lowering_reports[0].1;
        summary.push_str(&format!(
            "[OK] {label}: {fmt_tag}={}B, .rsk={}B, demoted_boxes={}, perceus_reused={}, peak_stack={}B, ret={exit_val}\n",
            out.executable.image_bytes.len(),
            out.rsk_bytes.len(),
            rep.demoted_box_count,
            rep.perceus_reused_slots,
            rep.peak_frame_bytes,
        ));
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_check_verifies_full_10_crate_pipeline_across_win64_linux_x64_and_aarch64() {
        let report = run_self_check().expect("10-crate pipeline passes end-to-end self-check");
        assert!(report.contains("PE32+"));
        assert!(report.contains("ELF64"));
        assert!(report.contains("perceus_reused=2"));
        assert!(report.contains("peak_stack=8B"));
        assert!(report.contains("ret=100"));
    }

    #[test]
    fn end_to_end_compiles_file_and_live_hot_patches_executable_without_relink() {
        let v1 = r#"
            pub fn helper(x: u64) -> u64 {
                let tmp = Box(x + 5);
                return *tmp;
            }
            pub fn main() -> u64 {
                let a = Box(30 + 12);
                return *a;
            }
        "#;
        let mut build =
            compile_crate_end_to_end("hot_app", v1, "main", TargetArch::X86_64Win64)
                .expect("initial build");
        assert_eq!(build.rsk_capsule.exports.len(), 2);

        let decoded_rsk =
            RskCapsule::decode_canonical(&build.rsk_bytes).expect("valid .rsk capsule");
        assert_eq!(decoded_rsk, build.rsk_capsule);

        // Compile updated `main` and hot-patch the live PE32+ executable image in place!
        let v2_main = "fn main() -> u64 { let a = Box(70 + 7); return *a; }";
        let mut ir = PlacementRvsdgStore::new();
        let rep = lower_unmodified_rust_fn(v2_main, &mut ir).expect("v2 lowers");
        let patch_art = condense_region_tier0(
            &ir,
            rep.region,
            CondenseConfig::default_for(TargetArch::X86_64Win64),
        )
        .expect("v2 condenses");

        build
            .executable
            .hot_patch_function("main", &patch_art)
            .expect("in-place PE32+ hot-patch succeeds");

        let slot = build.executable.slots["main"];
        let extracted = werx_codegen::CondensedArtifact {
            target: TargetArch::X86_64Win64,
            code_bytes: build.executable.image_bytes
                [slot.body_file_offset..slot.body_file_offset + slot.active_len]
                .to_vec(),
            aligned_frame_bytes: patch_art.aligned_frame_bytes,
            pinned_cap_regs: Vec::new(),
        };
        assert_eq!(simulate_condensed_u64(&extracted, &[]), Ok(77));
    }
}
