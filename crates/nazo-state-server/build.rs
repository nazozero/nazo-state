//! Compile the small command identity/flag projection. The complete JSON stays
//! available for COMMAND introspection, ACL key specifications and documentation.
use serde_json::Value;
use std::{collections::BTreeMap, env, fmt::Write, fs, path::PathBuf};

fn main() {
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let mut generated = String::new();
    for (constant, path) in [
        ("COMMANDS", "src/commands/catalog.json"),
        #[cfg(feature = "sentinel")]
        ("SENTINEL_COMMANDS", "src/sentinel/catalog.json"),
    ] {
        println!("cargo:rerun-if-changed={path}");
        let source = fs::read_to_string(path).expect("command catalog source");
        let catalog: BTreeMap<String, Vec<Value>> =
            serde_json::from_str(&source).expect("command catalog");
        let catalog = if constant == "COMMANDS" {
            let path = "src/commands/documentation.json";
            println!("cargo:rerun-if-changed={path}");
            let documentation = fs::read_to_string(path).expect("command documentation source");
            #[cfg(any(
                not(feature = "lua"),
                not(feature = "vector"),
                not(feature = "timeseries"),
                not(feature = "probabilistic"),
                not(feature = "json"),
                not(feature = "search"),
                not(feature = "replication"),
                not(feature = "cluster")
            ))]
            let (source, documentation, catalog) = {
                let mut documents: BTreeMap<String, Value> =
                    serde_json::from_str(&documentation).expect("command documentation");
                assert!(
                    documents.keys().eq(catalog.keys()),
                    "catalog/documentation names"
                );
                // Generate catalog, documentation and metadata from the same
                // capability admission. Replication controls predate the optional
                // module tags; WAIT and ROLE also serve standalone connections.
                documents.retain(|name, document| {
                    if document["group"] == "scripting" && !cfg!(feature = "lua") {
                        return false;
                    }
                    if !cfg!(feature = "replication")
                        && matches!(
                            name.as_str(),
                            "failover" | "psync" | "replconf" | "replicaof" | "slaveof" | "sync"
                        )
                    {
                        return false;
                    }
                    if !cfg!(feature = "cluster")
                        && (matches!(
                            name.as_str(),
                            "cluster"
                                | "asking"
                                | "readonly"
                                | "readwrite"
                                | "search.clusterinfo"
                                | "search.clusterrefresh"
                        ) || name.starts_with("cluster|"))
                    {
                        return false;
                    }
                    match document.get("module").and_then(Value::as_str) {
                        Some("vectorset") => cfg!(feature = "vector"),
                        Some("timeseries") => cfg!(feature = "timeseries"),
                        Some("bf") => cfg!(feature = "probabilistic"),
                        Some("search") => cfg!(feature = "search"),
                        Some("ReJSON") => cfg!(feature = "json"),
                        _ => true,
                    }
                });
                let mut catalog = catalog;
                catalog.retain(|name, _| documents.contains_key(name));
                (
                    serde_json::to_string(&catalog).expect("filtered command catalog"),
                    serde_json::to_string(&documents).expect("filtered command documentation"),
                    catalog,
                )
            };
            // Full builds retain the captured source bytes verbatim.
            fs::write(output.join("command_catalog.json"), source).expect("command catalog output");
            fs::write(output.join("command_documentation.json"), documentation)
                .expect("command documentation output");
            catalog
        } else {
            catalog
        };
        writeln!(generated, "static {constant}: &[Metadata] = &[").unwrap();
        for (name, row) in &catalog {
            assert!(name.is_ascii() && *name == name.to_ascii_lowercase());
            let prefix = format!("{name}|");
            let family = catalog
                .range(prefix.clone()..)
                .next()
                .is_some_and(|(key, _)| key.starts_with(&prefix));
            let flags = row[2].as_array().expect("command flags");
            let has = |flag: &str| flags.iter().any(|value| value == flag);
            writeln!(
                generated,
                "Metadata {{ lookup: {name:?}, display: {:?}, arity: {}, family: {family}, skip_slowlog: {}, writes: {}, allow_busy: {}, no_auth: {}, #[cfg(any(feature = \"lua\", test))] no_script: {} }},",
                row[0].as_str().expect("command name"),
                row[1].as_i64().expect("command arity"),
                has("skip_slowlog"),
                has("write") || has("may_replicate"),
                has("allow_busy"),
                has("no_auth"),
                has("noscript"),
            )
            .unwrap();
        }
        writeln!(generated, "];\n").unwrap();
        assert!(catalog.len() < u16::MAX as usize);
        if constant == "COMMANDS" {
            // These native handlers intentionally have no introspection row.
            // Keep their execution identities distinct from one another and
            // from both registered commands and the unknown-name sentinel.
            let execution_only = ["NZSYNC", "NZCHECKPOINT", "BITCONVERT", "BITROAROP"];
            assert!(catalog.len() + execution_only.len() < u16::MAX as usize);
            for name in execution_only {
                assert!(!catalog.contains_key(&name.to_ascii_lowercase()));
            }
            writeln!(
                generated,
                "const NATIVE_ID_LIMIT: u16 = {};",
                catalog.len() + execution_only.len()
            )
            .unwrap();
            writeln!(
                generated,
                "pub(crate) const fn native_literal(uppercase: &[u8]) -> NativeIndex {{ match uppercase {{"
            )
            .unwrap();
            for (index, name) in catalog.keys().enumerate() {
                writeln!(
                    generated,
                    "b{:?} => NativeIndex({index}),",
                    name.to_ascii_uppercase()
                )
                .unwrap();
            }
            for (offset, name) in execution_only.iter().enumerate() {
                writeln!(
                    generated,
                    "b{name:?} => NativeIndex({}),",
                    catalog.len() + offset
                )
                .unwrap();
            }
            writeln!(generated, "_ => NativeIndex(u16::MAX), }} }}").unwrap();
            writeln!(
                generated,
                "static NATIVE_EXECUTION_ONLY: &[(&[u8], NativeIndex)] = &["
            )
            .unwrap();
            for name in execution_only {
                writeln!(generated, "(b{name:?}, native_literal(b{name:?})),").unwrap();
            }
            writeln!(generated, "];\n").unwrap();
            writeln!(
                generated,
                "#[cfg(test)] static NATIVE_LITERAL_INDICES: &[NativeIndex] = &["
            )
            .unwrap();
            for name in catalog.keys() {
                writeln!(
                    generated,
                    "native_literal(b{:?}),",
                    name.to_ascii_uppercase()
                )
                .unwrap();
            }
            writeln!(generated, "];\n").unwrap();
        }
        let mut slots = vec![u16::MAX; (catalog.len() * 2).next_power_of_two()];
        for (index, name) in catalog.keys().enumerate() {
            let hash = name.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            });
            let mut at = hash as usize & (slots.len() - 1);
            while slots[at] != u16::MAX {
                at = (at + 1) & (slots.len() - 1);
            }
            slots[at] = index as u16;
        }
        writeln!(generated, "static {constant}_SLOTS: &[u16] = &{slots:?};").unwrap();
        writeln!(
            generated,
            "const {constant}_MAX: usize = {};",
            catalog.keys().map(String::len).max().unwrap()
        )
        .unwrap();
    }
    fs::write(output.join("command_metadata.rs"), generated).expect("command metadata output");
}
