// SPDX-License-Identifier: MIT OR Apache-2.0

//! `cargo-werx` CLI driver for compiling unmodified Rust modules into verified PE32+ / ELF64
//! native executables and ULSC `.rsk` Dekker interchange capsules.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::process;
use werx_cli::{compile_crate_end_to_end, run_self_check};
use werx_codegen::TargetArch;

fn print_usage() {
    eprintln!(
        "Usage:\n  \
         cargo-werx [werx] self-check\n  \
         cargo-werx [werx] build <input.rs> [--target win64|linux-x64|linux-arm64] [--out <bin>] [--emit-rsk <file.rsk>]"
    );
}

fn parse_target(spec: &str) -> Result<TargetArch, String> {
    match spec {
        "win64" | "x86_64-pc-windows-msvc" => Ok(TargetArch::X86_64Win64),
        "linux-x64" | "x86_64-unknown-linux-gnu" => Ok(TargetArch::X86_64SysV),
        "linux-arm64" | "aarch64-unknown-linux-gnu" => Ok(TargetArch::AArch64),
        other => Err(format!("Unsupported target `{other}`")),
    }
}

fn default_host_target() -> TargetArch {
    if cfg!(target_os = "windows") {
        TargetArch::X86_64Win64
    } else if cfg!(target_arch = "aarch64") {
        TargetArch::AArch64
    } else {
        TargetArch::X86_64SysV
    }
}

fn main() {
    let mut args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("werx") {
        args.remove(0);
    }

    match args.first().map(String::as_str) {
        None | Some("self-check") | Some("--self-check") => match run_self_check() {
            Ok(report) => {
                print!("{report}");
            }
            Err(err) => {
                eprintln!("werx self-check failed: {err}");
                process::exit(1);
            }
        },
        Some("build") => {
            let Some(input_path) = args.get(1).cloned() else {
                print_usage();
                process::exit(2);
            };
            let mut target = default_host_target();
            let mut out_bin: Option<String> = None;
            let mut out_rsk: Option<String> = None;

            let mut idx = 2usize;
            while idx < args.len() {
                match args[idx].as_str() {
                    "--target" => {
                        let Some(val) = args.get(idx + 1) else {
                            print_usage();
                            process::exit(2);
                        };
                        target = match parse_target(val) {
                            Ok(t) => t,
                            Err(e) => {
                                eprintln!("{e}");
                                process::exit(2);
                            }
                        };
                        idx += 2;
                    }
                    "--out" => {
                        out_bin = args.get(idx + 1).cloned();
                        idx += 2;
                    }
                    "--emit-rsk" => {
                        out_rsk = args.get(idx + 1).cloned();
                        idx += 2;
                    }
                    _ => {
                        print_usage();
                        process::exit(2);
                    }
                }
            }

            let src = match fs::read_to_string(&input_path) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("Failed to read `{input_path}`: {e}");
                    process::exit(1);
                }
            };

            let built = match compile_crate_end_to_end("app", &src, "main", target) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("Compilation failed: {e}");
                    process::exit(1);
                }
            };

            if let Some(bin_path) = out_bin {
                if let Err(e) = fs::write(&bin_path, &built.executable.image_bytes) {
                    eprintln!("Failed writing executable `{bin_path}`: {e}");
                    process::exit(1);
                }
                println!(
                    "Wrote {} ({} bytes)",
                    bin_path,
                    built.executable.image_bytes.len()
                );
            }

            if let Some(rsk_path) = out_rsk {
                if let Err(e) = fs::write(&rsk_path, &built.rsk_bytes) {
                    eprintln!("Failed writing .rsk capsule `{rsk_path}`: {e}");
                    process::exit(1);
                }
                println!("Wrote {} ({} bytes)", rsk_path, built.rsk_bytes.len());
            }
        }
        _ => {
            print_usage();
            process::exit(2);
        }
    }
}
