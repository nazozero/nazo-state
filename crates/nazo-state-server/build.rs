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
        let mut native_literals = String::new();
        let mut native_literal_tests = String::new();
        writeln!(generated, "static {constant}: &[Metadata] = &[").unwrap();
        for (index, (name, row)) in catalog.iter().enumerate() {
            assert!(name.is_ascii() && *name == name.to_ascii_lowercase());
            if constant == "COMMANDS" {
                let uppercase = name.to_ascii_uppercase();
                writeln!(
                    native_literals,
                    "        b{uppercase:?} => NativeIndex({index}),"
                )
                .unwrap();
                writeln!(native_literal_tests, "    native_literal(b{uppercase:?}),").unwrap();
            }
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
            writeln!(
                generated,
                "// Called in inline const blocks at exact native dispatch arms.\npub(crate) const fn native_literal(uppercase: &[u8]) -> NativeIndex {{\n    match uppercase {{\n{native_literals}        _ => NativeIndex(u16::MAX),\n    }}\n}}\n\n#[cfg(test)]\nconst NATIVE_LITERAL_INDICES: &[NativeIndex] = &[\n{native_literal_tests}];\n"
            )
            .unwrap();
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
