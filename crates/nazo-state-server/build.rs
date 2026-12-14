//! Project the pinned command sources into hot identities and cold details.
#[path = "build/documents.rs"]
mod documents;
use serde_json::Value;
use std::{collections::BTreeMap, env, fmt::Write, fs, path::PathBuf};

fn main() {
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let mut generated = String::new();
    let mut fragments = documents::Documents::default();
    let mut specs = BTreeMap::new();
    let mut details = Vec::new();
    for (constant, path) in [
        ("COMMANDS", "src/commands/catalog.json"),
        #[cfg(feature = "sentinel")]
        ("SENTINEL_COMMANDS", "src/sentinel/catalog.json"),
    ] {
        println!("cargo:rerun-if-changed={path}");
        let source = fs::read_to_string(path).expect("command catalog source");
        let mut catalog: BTreeMap<String, Vec<Value>> =
            serde_json::from_str(&source).expect("command catalog");
        let doc_path = path.replace("catalog.json", "documentation.json");
        println!("cargo:rerun-if-changed={doc_path}");
        let mut documents: BTreeMap<String, Value> =
            serde_json::from_slice(&fs::read(doc_path).unwrap()).expect("command documentation");
        assert!(
            documents.keys().eq(catalog.keys()),
            "catalog/documentation names"
        );
        if constant == "COMMANDS" {
            // Generate catalog, documentation and metadata from the same
            // capability admission. Replication controls predate the optional
            // module tags; WAIT and ROLE also serve standalone connections.
            documents.retain(|name, document| {
                if document["group"] == "scripting" {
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
                let module = document.get("module").and_then(Value::as_str);
                [
                    ("vectorset", cfg!(feature = "vector")),
                    ("timeseries", cfg!(feature = "timeseries")),
                    ("bf", cfg!(feature = "probabilistic")),
                    ("search", cfg!(feature = "search")),
                    ("ReJSON", cfg!(feature = "json")),
                ]
                .into_iter()
                .all(|(name, enabled)| enabled || module != Some(name))
            });
            catalog.retain(|name, _| documents.contains_key(name));
            // Reference used only by the parity tests.
            fs::write(
                output.join("command_catalog.json"),
                serde_json::to_vec(&catalog).unwrap(),
            )
            .unwrap();
        }
        writeln!(generated, "static {constant}: &[Metadata] = &[").unwrap();
        let names: Vec<_> = catalog.keys().collect();
        for (name, row) in &catalog {
            let prefix = format!("{name}|");
            let start = names.partition_point(|key| *key < &prefix);
            let end = start + names[start..].partition_point(|key| key.starts_with(&prefix));
            let family = end > start;
            let detail = u16::try_from(details.len()).unwrap();
            let strings = |field: usize| {
                row[field]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s.as_str().unwrap())
                    .collect::<Vec<_>>()
            };
            let spec_id = specs.len();
            let spec = specs.entry(row[8].to_string()).or_insert(spec_id);
            let document = &documents[name];
            let module = document.get("module").and_then(Value::as_str);
            let mut tokens = vec![];
            fragments.encode(&mut tokens, document, &documents, &catalog);
            details.push(format!("Details {{ children: {start}..{end}, flags: &{:?}, categories: &{:?}, tips: &{:?}, positions: [{},{},{}], specs: &SPEC_{spec}, module: {module:?}, document: &{tokens:?} }},",strings(2),strings(6),strings(7),row[3],row[4],row[5]));
            assert!(name.is_ascii() && *name == name.to_ascii_lowercase());
            let flags = row[2].as_array().expect("command flags");
            let has = |flag: &str| flags.iter().any(|value| value == flag);
            writeln!(
                generated,
                "Metadata {{ detail: {detail}, lookup: {name:?}, display: {:?}, arity: {}, family: {family}, skip_slowlog: {}, writes: {}, allow_busy: {}, no_auth: {}, #[cfg(test)] no_script: {} }},",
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
    fragments.finish(&output, &mut generated);
    for (json, id) in specs {
        writeln!(
            generated,
            "static SPEC_{id}: Spec = Spec({json:?}, std::sync::OnceLock::new());"
        )
        .unwrap();
    }
    writeln!(
        generated,
        "static DETAILS: &[Details] = &[\n{}];",
        details.join("\n")
    )
    .unwrap();
    fs::write(output.join("command_metadata.rs"), generated).expect("command metadata output");
}
