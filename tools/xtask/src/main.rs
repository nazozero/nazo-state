//! Native optimized builds. Packaging and cross compilation live in tools/pgo.
#![forbid(unsafe_code)]

mod layout;
mod sweep;
mod training;
mod workloads;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use tempfile::tempdir_in;

const SERVER: &str = "nazo-state-server";
const HOST: &str = "x86_64-unknown-linux-gnu";
const STORAGE_PHASES: [&str; 4] = ["write", "sync", "disk", "tiered"];
const HELP: &str = "cargo xtask pgo [--p1] [--tls | --single-tls] [--out-dir DIR]";

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd.status().with_context(|| format!("running {cmd:?}"))?;
    ensure!(status.success(), "{cmd:?} exited with {status}");
    Ok(())
}

fn output(cmd: &mut Command) -> Result<String> {
    let out = cmd.output().with_context(|| format!("running {cmd:?}"))?;
    ensure!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8(out.stdout)?)
}

fn tools() -> Result<PathBuf> {
    let host = output(Command::new("rustc").arg("-vV"))?;
    ensure!(
        host.lines()
            .any(|line| line.strip_prefix("host: ") == Some(HOST)),
        "native PGO requires {HOST}"
    );
    let sysroot = output(Command::new("rustc").args(["--print", "sysroot"]))?;
    let tools = Path::new(sysroot.trim())
        .join("lib/rustlib")
        .join(HOST)
        .join("bin");
    for name in ["llvm-profdata", "rust-lld"] {
        ensure!(
            tools.join(name).is_file(),
            "missing {name}, run rustup component add llvm-tools-preview"
        );
    }
    Ok(tools)
}

fn pack_relative_relocs() -> bool {
    let Ok(version) = output(Command::new("getconf").arg("GNU_LIBC_VERSION")) else {
        return false;
    };
    let mut parts = version.trim().trim_start_matches("glibc ").split('.');
    matches!(
        (
            parts.next(),
            parts.next().and_then(|s| s.parse::<u32>().ok())
        ),
        (Some("2"), Some(36..))
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Variant {
    Plain,
    Tls,
    Entry,
}

fn build(work: &Path, tools: &Path, variant: Variant, p1: bool) -> Result<PathBuf> {
    let compile = |stage: &str, mut flags: Vec<String>| -> Result<PathBuf> {
        let dest = work.join(stage);
        let mut cargo = Command::new(env!("CARGO"));
        cargo.args([
            "build",
            "--release",
            "--locked",
            "-p",
            SERVER,
            "--bin",
            SERVER,
            "--features",
            "disk",
            "--target",
            HOST,
        ]);
        match variant {
            Variant::Entry => flags.push("--cfg=nazo_tls_entry".into()),
            Variant::Tls => {
                cargo.args(["--features", "tls"]);
            }
            Variant::Plain => {}
        }
        run(cargo
            .env("NAZO_DISABLE_LAYOUT_SCRIPT", "1")
            .env("CARGO_TARGET_DIR", &dest)
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f")))?;
        Ok(dest.join(HOST).join("release").join(SERVER))
    };

    let generator = compile(
        "instrument",
        vec![format!("-Cprofile-generate={}", work.display())],
    )?;
    for phase in ["startup", "hot", "common", "warm"]
        .into_iter()
        .chain(STORAGE_PHASES)
    {
        training::run(&generator, work, phase, None)?;
    }
    let profile = work.join("train.profdata");
    run(Command::new(tools.join("llvm-profdata"))
        .current_dir(work)
        .args([
            "merge",
            "-weighted-input=16,hot.profraw",
            "common.profraw",
            "warm.profraw",
            "startup.profraw",
        ])
        .args(STORAGE_PHASES.map(|phase| format!("{phase}.profraw")))
        .arg("-o")
        .arg(&profile))?;

    let mut flags = vec![
        format!("-Cprofile-use={}", profile.display()),
        "-Clink-arg=-Wl,--call-graph-profile-sort=cdsort".into(),
    ];
    if pack_relative_relocs() {
        flags.push("-Clink-arg=-Wl,-z,pack-relative-relocs".into());
    }
    let order = !p1 && tools.join("llvm-nm").is_file();
    if order {
        flags.push(format!(
            "-Clink-arg=-Wl,--reproduce={}/repro.tar",
            work.display()
        ));
    }
    let first = compile("use", flags)?;
    if order {
        layout::optimize(work, tools, &generator, first)
    } else {
        println!(
            "P1: profile-use ({})",
            if p1 { "requested" } else { "llvm-nm missing" }
        );
        Ok(first)
    }
}

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("pgo") => {}
        Some("--help" | "-h") => {
            println!("{HELP}");
            return Ok(());
        }
        _ => bail!(HELP),
    }
    let (mut p1, mut tls, mut single, mut dest) = (false, false, false, None);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--p1" => p1 = true,
            "--tls" => tls = true,
            "--single-tls" => single = true,
            "--out-dir" => dest = Some(PathBuf::from(args.next().context(HELP)?)),
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            _ => bail!("unknown option {flag}\n{HELP}"),
        }
    }
    ensure!(!tls || !single, "{HELP}");
    let tools = tools()?;
    let mut official = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/official");
    if tls {
        official.push("tls");
    } else if single {
        official.push("single-tls");
    }
    let dest = dest.unwrap_or(official);
    fs::create_dir_all(&dest)?;
    let dest = dest.canonicalize()?;
    let staging = tempdir_in(&dest)?;
    let stage = staging.path();
    let variants: &[_] = if tls {
        &[
            (Variant::Entry, SERVER),
            (Variant::Tls, "nazo-state-server-tls"),
        ]
    } else if single {
        &[(Variant::Tls, SERVER)]
    } else {
        &[(Variant::Plain, SERVER)]
    };
    for &(variant, name) in variants {
        let scratch = tempdir_in(stage)?;
        let binary = build(scratch.path(), &tools, variant, p1)?;
        training::run(&binary, scratch.path(), "check", None)?;
        fs::rename(binary, stage.join(name))?;
    }
    if tls {
        training::run(&stage.join(SERVER), stage, "check", None)?;
    }
    for &(_, name) in variants.iter().rev() {
        fs::rename(stage.join(name), dest.join(name))?;
    }
    println!("{}", dest.join(SERVER).display());
    Ok(())
}
