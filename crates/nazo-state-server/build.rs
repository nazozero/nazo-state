//! Project the pinned command sources into hot identities and cold details.
#[path = "build/documents.rs"]
mod documents;
use serde_json::Value;
use std::{collections::BTreeMap, env, fmt::Write, fs, path::PathBuf};

// IDs keep per-command details in read-only storage without relocations.
fn intern<T: Eq>(items: &mut Vec<T>, item: T) -> u16 {
    let index = items.iter().position(|x| *x == item).unwrap_or_else(|| {
        items.push(item);
        items.len() - 1
    });
    u16::try_from(index).unwrap()
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(nazo_tls_entry)");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let mut generated = String::new();
    let mut fragments = documents::Documents::default();
    let mut specs = Vec::new();
    let mut lists = Vec::new();
    let mut modules = Vec::new();
    let mut tokens = Vec::new();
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
                    return cfg!(feature = "lua")
                        && matches!(
                            name.as_str(),
                            "eval"
                                | "eval_ro"
                                | "evalsha"
                                | "evalsha_ro"
                                | "script"
                                | "script|help"
                                | "script|load"
                                | "script|exists"
                                | "script|flush"
                                | "function"
                                | "function|load"
                                | "function|dump"
                                | "function|delete"
                                | "function|restore"
                                | "function|flush"
                                | "function|list"
                                | "function|help"
                                | "function|stats"
                                | "fcall"
                                | "fcall_ro"
                        );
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
            let [flags, categories, tips] = [2, 6, 7].map(|field| {
                let strings = row[field]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s.as_str().unwrap().to_owned())
                    .collect::<Vec<_>>();
                intern(&mut lists, strings)
            });
            let spec = intern(&mut specs, row[8].to_string());
            let document = &documents[name];
            let module = intern(
                &mut modules,
                document
                    .get("module")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            );
            let begin = tokens.len();
            fragments.encode(&mut tokens, document, &documents, &catalog);
            let limit = tokens.len();
            details.push(format!(
                "Details {{ children: {start}..{end}, flags: {flags}, categories: {categories}, tips: {tips}, positions: [{},{},{}], specs: {spec}, module: {module}, document: {begin}..{limit} }},",
                row[3],row[4],row[5]
            ));
            assert!(name.is_ascii() && *name == name.to_ascii_lowercase());
            let flags = row[2].as_array().expect("command flags");
            let has = |flag: &str| flags.iter().any(|value| value == flag);
            writeln!(
                generated,
                "Metadata {{ detail: {detail}, lookup: {name:?}, display: {:?}, arity: {}, family: {family}, skip_slowlog: {}, writes: {}, deny_oom: {}, allow_busy: {}, no_auth: {}, #[cfg(test)] no_script: {} }},",
                row[0].as_str().expect("command name"),
                row[1].as_i64().expect("command arity"),
                has("skip_slowlog"),
                has("write") || has("may_replicate"),
                has("denyoom"),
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
        if constant == "COMMANDS" {
            writeln!(generated, "pub(crate) mod id {{").unwrap();
            for (const_name, lookup) in [
                ("PING", "ping"),
                ("GET", "get"),
                ("SET", "set"),
                ("EXISTS", "exists"),
                ("DEL", "del"),
                ("UNLINK", "unlink"),
                ("GETDEL", "getdel"),
                ("INCR", "incr"),
                ("DECR", "decr"),
                ("INCRBY", "incrby"),
                ("DECRBY", "decrby"),
                ("SETEX", "setex"),
                ("PSETEX", "psetex"),
                ("GETEX", "getex"),
                ("EXPIRE", "expire"),
                ("PEXPIRE", "pexpire"),
                ("EXPIREAT", "expireat"),
                ("PEXPIREAT", "pexpireat"),
                ("TTL", "ttl"),
                ("PTTL", "pttl"),
                ("PERSIST", "persist"),
                ("MGET", "mget"),
                ("MSET", "mset"),
                ("STRLEN", "strlen"),
                ("ECHO", "echo"),
            ] {
                let index = catalog
                    .keys()
                    .position(|k| k == lookup)
                    .unwrap_or_else(|| panic!("missing core command {lookup} in catalog"));
                writeln!(
                    generated,
                    "    pub(crate) const {const_name}: u16 = {index};"
                )
                .unwrap();
            }
            writeln!(generated, "}}\n").unwrap();
        }
    }
    fragments.finish(&output, &mut generated);
    writeln!(generated, "static DOC_TOKENS: &[u16] = &{tokens:?};").unwrap();
    writeln!(generated, "static MODULES: &[Option<&str>] = &{modules:?};").unwrap();
    writeln!(generated, "static LISTS: &[&[&str]] = &[").unwrap();
    for list in lists {
        writeln!(generated, "&{list:?},").unwrap();
    }
    writeln!(generated, "];\nstatic SPECS: [Spec; {}] = [", specs.len()).unwrap();
    for json in specs {
        writeln!(generated, "Spec({json:?}, std::sync::OnceLock::new()),").unwrap();
    }
    writeln!(generated, "];").unwrap();
    writeln!(
        generated,
        "static DETAILS: &[Details] = &[\n{}];",
        details.join("\n")
    )
    .unwrap();
    fs::write(output.join("command_metadata.rs"), generated).expect("command metadata output");
    println!("cargo:rerun-if-changed=layout-linux.lds");
    println!("cargo:rerun-if-env-changed=NAZO_DISABLE_LAYOUT_SCRIPT");
    println!("cargo:rerun-if-env-changed=CARGO_ENCODED_RUSTFLAGS");
    let rustflags = env::var("CARGO_ENCODED_RUSTFLAGS")
        .or_else(|_| env::var("RUSTFLAGS"))
        .unwrap_or_default();
    let uses_mold = rustflags.contains("mold");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
        && env::var_os("NAZO_DISABLE_LAYOUT_SCRIPT").is_none()
        && !uses_mold
    {
        let dir = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
        if !dir.contains(',') {
            println!("cargo:rustc-link-arg-bin=nazo-state-server=-Wl,-T,{dir}/layout-linux.lds");
            // A native glibc build can pack PIE relative relocations. Keep
            // cross builds and older or unknown loaders on plain RELA.
            if env::var("HOST") == env::var("TARGET")
                && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
                && !rustflags.contains("sysroot")
                && std::process::Command::new("getconf")
                    .arg("GNU_LIBC_VERSION")
                    .output()
                    .is_ok_and(|o| {
                        o.status.success()
                            && String::from_utf8_lossy(&o.stdout)
                                .trim()
                                .strip_prefix("glibc 2.")
                                .and_then(|minor| minor.parse::<u32>().ok())
                                .is_some_and(|minor| minor >= 36)
                    })
            {
                println!("cargo:rustc-link-arg-bin=nazo-state-server=-Wl,-z,pack-relative-relocs");
            }
        }
    }
}
