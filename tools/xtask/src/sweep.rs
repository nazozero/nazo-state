//! Consume only the shared requests. Reply expectations belong to the protocol checks.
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

fn eligible(name: &str, groups: &[String]) -> bool {
    let has = |tags: &[&str]| groups.iter().any(|g| tags.contains(&g.as_str()));
    if has(&[
        "@admin",
        "@dangerous",
        "@connection",
        "@pubsub",
        "@scripting",
        "@transaction",
    ]) || (has(&["@blocking"]) && !matches!(name, "xread" | "xreadgroup"))
        || (has(&["@search"]) && !has(&["@read", "@write"]) && name != "ft.create")
        || [".debug", ".loadchunk", ".scandump", ".profile"]
            .iter()
            .any(|s| name.ends_with(s))
    {
        return false;
    }
    // Data types supply their own ACL category. Vector commands have none.
    groups.iter().any(|g| {
        !matches!(
            g.as_str(),
            "@fast" | "@slow" | "@read" | "@write" | "@blocking"
        )
    }) || (groups.is_empty() && name.starts_with('v'))
}

fn required(catalog: &str) -> Result<BTreeSet<String>> {
    let rows: BTreeMap<String, serde_json::Value> = serde_json::from_str(catalog)?;
    let mut names = BTreeSet::new();
    let mut families = BTreeSet::new();
    for (name, mut row) in rows {
        // COMMAND's seventh field holds ACL categories.
        let acl = row
            .get_mut(6)
            .with_context(|| format!("missing ACL categories for {name}"))?;
        let groups: Vec<String> = serde_json::from_value(acl.take())?;
        if eligible(&name, &groups) {
            if let Some((root, _)) = name.split_once('|') {
                families.insert(root.to_owned());
            }
            names.insert(name);
        }
    }
    // A container is not a separate request. When only the parent has a
    // data category (FT.CURSOR), count it once instead.
    names.retain(|name| !families.contains(name));
    ensure!(!names.is_empty(), "no data commands in the catalog");
    Ok(names)
}

fn validate(cases: &[Scenario], required: &BTreeSet<String>) -> Result<()> {
    let mut missing = required.clone();
    for case in cases {
        ensure!(!case.commands.is_empty(), "empty scenario: {}", case.name);
        for args in &case.commands {
            let word = |i| -> Result<String> {
                let arg: &Arg = args
                    .get(i)
                    .with_context(|| format!("missing command or subcommand in {}", case.name))?;
                Ok(std::str::from_utf8(arg.bytes())?.to_ascii_lowercase())
            };
            let mut name = word(0)?;
            ensure!(!name.contains('|'), "expected separate command arguments");
            if !required.contains(&name) {
                name = format!("{name}|{}", word(1)?);
            }
            ensure!(
                required.contains(&name)
                    && args.len() <= 512
                    && !(matches!(name.as_str(), "xread" | "xreadgroup")
                        && args
                            .iter()
                            .any(|arg| arg.bytes().eq_ignore_ascii_case(b"BLOCK"))),
                "invalid data request {name} in {}",
                case.name
            );
            missing.remove(&name);
        }
    }
    ensure!(
        missing.is_empty(),
        "add examples to tools/command_cases.json for {missing:?}"
    );
    Ok(())
}

fn replay(mut send: impl FnMut(&[Arg]) -> Result<()>) -> Result<usize> {
    let cases: Vec<Scenario> = serde_json::from_str(include_str!("../../command_cases.json"))?;
    let names = required(include_str!(
        "../../../crates/nazo-state-server/src/commands/catalog.json"
    ))?;
    validate(&cases, &names)?;
    for case in cases {
        for args in case.commands {
            send(&args).with_context(|| {
                format!(
                    "{}: {}",
                    case.name,
                    String::from_utf8_lossy(args[0].bytes())
                )
            })?;
        }
    }
    Ok(names.len())
}

pub fn run(client: &mut Client) -> Result<()> {
    let total = replay(|args| client.request_args(args.iter().map(Arg::bytes), success))?;
    println!("Sweep: {total} / {total} data commands and subcommands");
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/sweep.rs"]
mod tests;
