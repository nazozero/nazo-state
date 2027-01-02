//! Optional P2. Reuse the exact inputs of the profile-use link, varying only
//! section order. A failed verification can never replace the verified P1.
mod residency;

use anyhow::{Context, Result, ensure};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{STORAGE_PHASES, output, run, training};

const ZONES: [&str; 8] = [
    "point", "startup", "writers", "everysec", "hot", "common", "storage", "warm",
];
type Symbols = BTreeMap<String, u64>;
type Counts = HashMap<String, u64>;

fn counts(text: &str, result: &mut Counts) -> Result<()> {
    // IR instrumentation need not count the entry edge. Approximate frequency
    // with the busiest block, without rewarding functions for having more blocks.
    let rows: Vec<_> = text.lines().collect();
    let mut nonzero = false;
    for (i, line) in rows.iter().enumerate() {
        if *line != "# Counter Values:" {
            continue;
        }
        ensure!(i >= 5, "incomplete LLVM profile header");
        let symbol = rows[i - 5].rsplit(';').next().unwrap();
        let n: usize = rows[i - 1].parse()?;
        let values = rows[i + 1..].get(..n).context("truncated counter values")?;
        let mut max = 0;
        for value in values {
            max = max.max(value.parse::<u64>()?);
        }
        if max != 0 {
            nonzero = true;
            *result.entry(symbol.into()).or_default() += max;
        }
    }
    ensure!(nonzero, "empty LLVM profile");
    Ok(())
}

fn symbols(tools: &Path, binary: &Path) -> Result<Symbols> {
    let text = output(
        Command::new(tools.join("llvm-nm"))
            .args(["--defined-only", "-S"])
            .arg(binary),
    )?;
    let mut entries = Symbols::new();
    for line in text.lines() {
        let mut fields = line.split_ascii_whitespace();
        if let (Some(addr), Some(size), Some("T" | "t"), Some(name), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) && u64::from_str_radix(size, 16)? != 0
        {
            entries.insert(name.to_owned(), u64::from_str_radix(addr, 16)?);
        }
    }
    Ok(entries)
}

fn rank(symbols: &Symbols, profiles: &[Counts]) -> Result<Vec<String>> {
    let mut ranks = Vec::new();
    let mut zones = [0usize; ZONES.len()];
    for (name, &addr) in symbols {
        let key = name
            .rsplit_once(".llvm.")
            .filter(|(_, suffix)| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
            .map_or(name.as_str(), |(s, _)| s);
        let startup = profiles[1].get(key).copied().unwrap_or(0);
        for (zone, profile) in profiles.iter().enumerate() {
            let hits = profile.get(key).copied().unwrap_or(0);
            if hits > if zone == 0 { startup } else { 0 } {
                ranks.push((zone, Reverse(hits), addr, name));
                zones[zone] += 1;
                break;
            }
        }
    }
    ensure!(!zones.contains(&0), "missing profile zone: {zones:?}");
    println!(
        "Profile zones: {:?}",
        ZONES.into_iter().zip(zones).collect::<Vec<_>>()
    );
    ranks.sort_unstable();
    // LLD must see at most one alias for each address.
    let mut seen = HashSet::new();
    Ok(ranks
        .into_iter()
        .filter(|rank| seen.insert(rank.2))
        .map(|(_, _, _, name)| name.clone())
        .collect())
}

fn verify(sequence: &[String], actual: &Symbols) -> Result<()> {
    let mut last = None;
    for name in sequence {
        let addr = actual
            .get(name)
            .with_context(|| format!("missing linked symbol {name}"))?;
        ensure!(
            last.is_none_or(|prev| prev < addr),
            "LLD did not preserve profile order at {name}"
        );
        last = Some(addr);
    }
    Ok(())
}

fn relink(work: &Path, tools: &Path, first: &Path) -> Result<PathBuf> {
    let mut profiles = Vec::new();
    for zone in ZONES {
        let mut hits = Counts::new();
        let phases: &[_] = if zone == "storage" {
            &STORAGE_PHASES
        } else {
            std::slice::from_ref(&zone)
        };
        for phase in phases {
            let text = output(
                Command::new(tools.join("llvm-profdata"))
                    .args(["show", "--text", "--all-functions", "--counts"])
                    .arg(work.join(format!("{phase}.profraw"))),
            )?;
            counts(&text, &mut hits).with_context(|| format!("reading {phase} profile"))?;
        }
        profiles.push(hits);
    }
    let original = symbols(tools, first)?;
    let ranked = rank(&original, &profiles)?;
    tar::Archive::new(fs::File::open(work.join("repro.tar"))?).unpack(work)?;
    let dir = work.join("repro");
    let response = fs::read_to_string(dir.join("response.txt"))?;
    let flags: Vec<_> = response
        .lines()
        .filter(|s| !s.starts_with("-o ") && !s.starts_with("--call-graph-profile-sort="))
        .collect();
    fs::write(dir.join("pass.rsp"), flags.join("\n") + "\n")?;
    let binary = work.join("optimized");
    let link = |names: &[String]| {
        fs::write(dir.join("temporary.order"), names.join("\n") + "\n")?;
        run(Command::new(tools.join("rust-lld"))
            .current_dir(&dir)
            .args([
                "-flavor",
                "gnu",
                "@pass.rsp",
                "--symbol-ordering-file=temporary.order",
                "--warn-symbol-ordering",
                "-o",
                "../optimized",
            ]))
    };
    let sequence = match residency::refine(work, tools, &binary, &original, &ranked, link) {
        Ok(order) => order,
        Err(e) if e.is::<residency::Unavailable>() || e.is::<training::Timeout>() => {
            eprintln!("Resident layout unavailable, using profile order: {e:#}");
            ranked
        }
        Err(e) => return Err(e),
    };
    link(&sequence)?;
    verify(&sequence, &symbols(tools, &binary)?)?;
    println!("P2: {} distinct addresses verified", sequence.len());
    Ok(binary)
}

fn select(first: PathBuf, result: Result<PathBuf>) -> Result<PathBuf> {
    match result {
        Err(e) if !training::fatal(&e) => {
            eprintln!("P2 unavailable, using P1: {e:#}");
            Ok(first)
        }
        other => other,
    }
}

pub fn optimize(work: &Path, tools: &Path, generator: &Path, first: PathBuf) -> Result<PathBuf> {
    // These extra profiles never contribute to compiler inlining decisions.
    let result = (|| {
        for phase in ["point", "writers", "everysec"] {
            training::run(generator, work, phase, None)?;
        }
        relink(work, tools, &first)
    })();
    select(first, result)
}
#[cfg(test)]
#[path = "../tests/unit/layout.rs"]
mod tests;
