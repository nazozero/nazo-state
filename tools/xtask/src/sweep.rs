//! Replay the native command contracts in order, including their setup writes.
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::training::{Client, success};

#[derive(Deserialize)]
struct Scenario {
    name: String,
    commands: Vec<Vec<Arg>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Arg {
    Text(String),
    Binary(Vec<u8>),
}

impl Arg {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Text(s) => s.as_bytes(),
            Self::Binary(b) => b,
        }
    }
}

fn eligible() -> Result<BTreeSet<String>> {
    let catalog: BTreeMap<String, serde_json::Value> = serde_json::from_str(include_str!(
        "../../../crates/nazo-state-server/src/commands/catalog.json"
    ))?;
    let mut roots = BTreeSet::new();
    for (name, row) in catalog {
        // COMMAND's seventh field holds ACL categories. Vector roots have none.
        let groups: Vec<String> = serde_json::from_value(row[6].clone())?;
        let has = |tags: &[&str]| groups.iter().any(|g| tags.contains(&g.as_str()));
        let data = has(&[
            "@keyspace",
            "@string",
            "@hash",
            "@set",
            "@list",
            "@sortedset",
            "@stream",
            "@bitmap",
            "@geo",
            "@hyperloglog",
            "@array",
            "@json",
            "@bloom",
            "@cuckoo",
            "@tdigest",
            "@topk",
            "@cms",
            "@timeseries",
            "@search",
        ]) || (name.starts_with('v') && groups.is_empty());
        if !data
            || has(&["@admin", "@dangerous", "@blocking"])
            || (has(&["@search"]) && !has(&["@read", "@write"]) && name != "ft.create")
            || [".debug", ".loadchunk", ".scandump", ".profile"]
                .iter()
                .any(|s| name.ends_with(s))
        {
            continue;
        }
        roots.insert(name.split('|').next().unwrap().to_owned());
    }
    ensure!(!roots.is_empty(), "no data commands in the catalog");
    Ok(roots)
}

fn replay(mut send: impl FnMut(&[Arg]) -> Result<()>) -> Result<usize> {
    let cases: Vec<Scenario> = serde_json::from_str(include_str!("../../command_cases.json"))?;
    let eligible = eligible()?;
    let mut missing = eligible.clone();
    for case in cases {
        ensure!(!case.commands.is_empty(), "empty scenario: {}", case.name);
        for args in case.commands {
            let first = args.first().context("empty command")?;
            let name = std::str::from_utf8(first.bytes())?.to_ascii_lowercase();
            // These two stream reads only block with an explicit BLOCK option.
            ensure!(
                (eligible.contains(&name) || matches!(name.as_str(), "xread" | "xreadgroup"))
                    && args.len() <= 512
                    && !args
                        .iter()
                        .any(|arg| arg.bytes().eq_ignore_ascii_case(b"BLOCK")),
                "invalid training command {name} in {}",
                case.name
            );
            send(&args).with_context(|| format!("{}: {name}", case.name))?;
            missing.remove(&name);
        }
    }
    ensure!(
        missing.is_empty(),
        "missing data command scenarios: {missing:?}"
    );
    Ok(eligible.len())
}

pub fn run(client: &mut Client) -> Result<()> {
    let total = replay(|args| client.request_args(args.iter().map(Arg::bytes), success))?;
    println!("Sweep: {total} / {total}");
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/sweep.rs"]
mod tests;
