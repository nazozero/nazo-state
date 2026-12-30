//! Check the pinned inputs before capability filtering can hide omissions.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn child_name(parent: &str, value: &Value) -> String {
    let name = value
        .as_str()
        .expect("subcommand name")
        .to_ascii_lowercase();
    assert!(
        name.split_once('|')
            .is_some_and(|(owner, _)| owner == parent),
        "subcommand {name} belongs to a different family than {parent}"
    );
    name
}

pub(super) fn validate(catalog: &BTreeMap<String, Vec<Value>>, docs: &BTreeMap<String, Value>) {
    assert!(
        docs.keys().eq(catalog.keys()),
        "catalog/documentation names"
    );
    let mut remaining: BTreeSet<_> = catalog
        .keys()
        .map(String::as_str)
        .filter(|name| name.contains('|'))
        .collect();
    for (parent, row) in catalog {
        // Some captured INFO rows embed copies. Only standalone rows drive generation.
        if let Some(nested) = row.get(9) {
            for fields in nested.as_array().expect("embedded subcommand rows") {
                let fields = fields.as_array().expect("embedded subcommand row");
                let name = child_name(parent, &fields[0]);
                assert_eq!(fields[..9], catalog[&name][..9], "embedded INFO for {name}");
            }
        }
        if let Some(children) = docs[parent].get("subcommands") {
            for child in children.as_array().expect("documented subcommands") {
                let name = child_name(parent, child);
                assert!(
                    remaining.remove(name.as_str()),
                    "unknown or duplicate documented subcommand {name}"
                );
            }
        }
    }
    assert!(
        remaining.is_empty(),
        "missing documented subcommands: {remaining:?}"
    );
}
