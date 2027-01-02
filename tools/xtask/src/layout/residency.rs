//! Intersect hot page neighbours by symbol across five links. Each link has
//! different addresses, so comparing page numbers across trials would be wrong.
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::{Symbols, symbols};
use crate::training;
use anyhow::{Context, Result, ensure};
use tempfile::tempdir_in;

// PGO targets native x86_64 Linux only.
const PAGE: u64 = 4096;
const TRIALS: usize = 5;

#[derive(Debug)]
pub(super) struct Unavailable;
impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("executable page presence unavailable")
    }
}

fn resident_pages(proc: &Path, binary: &Path) -> Result<HashSet<u64>> {
    let mut entries = File::open(proc.join("pagemap"))?;
    let mut pages = HashSet::new();
    let mut base = None;
    for line in fs::read_to_string(proc.join("maps"))?.lines() {
        let Some(path) = line.find('/') else { continue };
        if Path::new(&line[path..]) != binary {
            continue;
        }
        let mut fields = line.split_ascii_whitespace();
        let (start, end) = fields
            .next()
            .and_then(|s| s.split_once('-'))
            .context("invalid mapping")?;
        let start = u64::from_str_radix(start, 16)?;
        let end = u64::from_str_radix(end, 16)?;
        let perms = fields.next().context("missing permissions")?;
        if u64::from_str_radix(fields.next().context("missing offset")?, 16)? == 0 {
            base = Some(start);
        }
        if !perms.contains('x') {
            continue;
        }
        let base = base.context("missing PIE base")?;
        let mut bytes = vec![0; ((end - start) / PAGE * 8) as usize];
        entries.seek(SeekFrom::Start(start / PAGE * 8))?;
        entries.read_exact(&mut bytes)?;
        for (i, entry) in bytes.as_chunks::<8>().0.iter().enumerate() {
            if u64::from_ne_bytes(*entry) >> 63 != 0 {
                pages.insert((start - base) / PAGE + i as u64);
            }
        }
    }
    ensure!(!pages.is_empty(), "no executable pages visible");
    Ok(pages)
}

fn trial_order(cold: &mut [String], trial: usize) {
    cold.sort_by_cached_key(|name| {
        let mut hasher = DefaultHasher::new();
        (trial, name).hash(&mut hasher);
        hasher.finish()
    });
}

fn update(hits: &mut HashSet<String>, symbols: &Symbols, pages: &HashSet<u64>, trial: usize) {
    let present = |addr: &u64| pages.contains(&(addr / PAGE));
    if trial == 0 {
        hits.extend(
            symbols
                .iter()
                .filter(|(_, addr)| present(addr))
                .map(|(name, _)| name.clone()),
        );
    } else {
        hits.retain(|name| symbols.get(name).is_some_and(present));
    }
}

fn promoted(symbols: &Symbols, ranked: &[String], groups: &[HashSet<String>]) -> Vec<String> {
    let addresses: HashSet<_> = ranked.iter().map(|name| symbols[name]).collect();
    let mut extra = BTreeMap::new();
    for (name, addr) in symbols {
        if name.starts_with("_R")
            && !addresses.contains(addr)
            && groups.iter().any(|g| g.contains(name))
        {
            extra.entry(*addr).or_insert(name);
        }
    }
    println!("Resident layout: {} additional Rust symbols", extra.len());
    let mut order = ranked.to_vec();
    order.extend(extra.into_values().cloned());
    order.sort_by_key(|name| {
        groups
            .iter()
            .position(|g| g.contains(name))
            .unwrap_or(groups.len())
    });
    order
}

pub(super) fn refine(
    work: &Path,
    tools: &Path,
    binary: &Path,
    original: &Symbols,
    ranked: &[String],
    link: impl Fn(&[String]) -> Result<()>,
) -> Result<Vec<String>> {
    let mut seen: HashSet<_> = ranked.iter().map(|name| original[name]).collect();
    let mut cold: Vec<_> = original
        .iter()
        .filter(|(name, addr)| name.starts_with("_R") && seen.insert(**addr))
        .map(|(name, _)| name.clone())
        .collect();
    // Startup and active pages for each of the two writer workloads.
    let mut groups: [HashSet<String>; 4] = Default::default();
    for trial in 0..TRIALS {
        if trial == 0 {
            link(ranked)?;
        } else {
            trial_order(&mut cold, trial);
            link(&[ranked, &cold].concat())?;
        }
        let current = symbols(tools, binary)?;
        for (i, phase) in ["writers", "everysec"].into_iter().enumerate() {
            let scratch = tempdir_in(work)?;
            let mut observe = |pid: u32, active: bool| {
                let pages = resident_pages(&Path::new("/proc").join(pid.to_string()), binary)
                    .context(Unavailable)?;
                update(
                    &mut groups[i * 2 + usize::from(active)],
                    &current,
                    &pages,
                    trial,
                );
                Ok(())
            };
            training::run(binary, scratch.path(), phase, Some(&mut observe))?;
        }
    }
    Ok(promoted(original, ranked, &groups))
}
#[cfg(test)]
#[path = "../../tests/unit/layout/residency.rs"]
mod tests;
