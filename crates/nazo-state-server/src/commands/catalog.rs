//! Introspection of commands registered by the standalone service. Metadata is
//! decoded once, on the first introspection request, outside normal dispatch.
use super::{Args, RespVersion, count, int, item, resp};
use serde_json::Value;
use std::{collections::BTreeMap, sync::OnceLock};

type Catalog = BTreeMap<String, Vec<Value>>;
fn catalog() -> &'static Catalog {
    static ENTRIES: OnceLock<Catalog> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        serde_json::from_str(if crate::sentinel::enabled() {
            include_str!("../sentinel/catalog.json")
        } else {
            include_str!("catalog.json")
        })
        .expect("command metadata")
    })
}
fn documentation() -> &'static BTreeMap<String, Value> {
    static ENTRIES: OnceLock<BTreeMap<String, Value>> = OnceLock::new();
    // Public protocol documentation captured from the pinned Redis 8.12.0
    // distribution. Only registered commands are exposed below.
    ENTRIES.get_or_init(|| {
        serde_json::from_str(if crate::sentinel::enabled() {
            include_str!("../sentinel/documentation.json")
        } else {
            include_str!("documentation.json")
        })
        .expect("command documentation")
    })
}

fn document(out: &mut Vec<u8>, value: &Value, ver: RespVersion) {
    match value {
        Value::String(s) => keyspec_string(out, s),
        Value::Number(n) => int(out, n.as_i64().expect("documentation integer")),
        Value::Array(values) => {
            count(out, b'*', values.len());
            for value in values {
                document(out, value, ver);
            }
        }
        Value::Object(fields) => {
            let resp3 = ver == RespVersion::Resp3;
            count(
                out,
                if resp3 { b'%' } else { b'*' },
                fields.len() * if resp3 { 1 } else { 2 },
            );
            for (key, value) in fields {
                keyspec_string(out, key);
                if matches!(key.as_str(), "flags" | "doc_flags") {
                    list(out, value, ver);
                } else if key == "history" {
                    let values = value.as_array().expect("documentation history");
                    count(out, if resp3 { b'~' } else { b'*' }, values.len());
                    for value in values {
                        document(out, value, ver);
                    }
                } else if key == "subcommands" {
                    let children = value.as_array().expect("documentation children");
                    let children = children.iter().filter_map(|name| {
                        let (name, row) = named(name.as_str()?.as_bytes())?;
                        Some((row[0].as_str()?, documentation().get(name)?))
                    });
                    count(
                        out,
                        if resp3 { b'%' } else { b'*' },
                        children.clone().count() * if resp3 { 1 } else { 2 },
                    );
                    for (name, value) in children {
                        keyspec_string(out, name);
                        document(out, value, ver);
                    }
                } else {
                    document(out, value, ver);
                }
            }
        }
        _ => unreachable!("command documentation value"),
    }
}

fn documents(a: Args<'_>, out: &mut Vec<u8>, ver: RespVersion) {
    let names = if a.len() == 2 {
        top().collect::<Vec<_>>()
    } else {
        a.tail(2).filter_map(named).collect::<Vec<_>>()
    };
    let entries = names
        .into_iter()
        .filter_map(|(name, row)| Some((row[0].as_str()?, documentation().get(name)?)));
    let resp3 = ver == RespVersion::Resp3;
    let start = out.len();
    count(
        out,
        if resp3 { b'%' } else { b'*' },
        entries.clone().count() * if resp3 { 1 } else { 2 },
    );
    for (name, value) in entries {
        keyspec_string(out, name);
        document(out, value, ver);
        if out.len() - start > resp::MAX_FRAME {
            out.truncate(start);
            resp::error(out, "-ERR array reply exceeds service limit");
            return;
        }
    }
}

fn help(a: Args<'_>, out: &mut Vec<u8>) {
    if a.len() != 2 {
        resp::wrong_arity(out, b"command|help");
        return;
    }
    let lines = [
        "COMMAND <subcommand> [<arg> [value] [opt] ...]. Subcommands are:",
        "(no subcommand)",
        "    Return details about all Redis commands.",
        "COUNT",
        "    Return the total number of commands in this Redis server.",
        "LIST",
        "    Return a list of all commands in this Redis server.",
        "INFO [<command-name> ...]",
        "    Return details about multiple Redis commands.",
        "    If no command names are given, documentation details for all",
        "    commands are returned.",
        "DOCS [<command-name> ...]",
        "    Return documentation details about multiple Redis commands.",
        "    If no command names are given, documentation details for all",
        "    commands are returned.",
        "GETKEYS <full-command>",
        "    Return the keys from a full Redis command.",
        "GETKEYSANDFLAGS <full-command>",
        "    Return the keys and the access flags from a full Redis command.",
        "HELP",
        "    Print this help.",
    ];
    count(out, b'*', lines.len());
    for line in lines {
        out.push(b'+');
        resp::error(out, line);
    }
}
fn keyspec_string(out: &mut Vec<u8>, s: &str) {
    resp::bulk(out, Some(s.as_bytes()));
}
fn list(out: &mut Vec<u8>, vals: &Value, ver: RespVersion) {
    let values = vals.as_array().unwrap();
    count(
        out,
        if ver == RespVersion::Resp3 {
            b'~'
        } else {
            b'*'
        },
        values.len(),
    );
    for v in values {
        out.push(b'+');
        resp::error(out, v.as_str().unwrap());
    }
}
fn tips(out: &mut Vec<u8>, vals: &Value, ver: RespVersion) {
    let values = vals.as_array().expect("command tips");
    count(
        out,
        if ver == RespVersion::Resp3 {
            b'~'
        } else {
            b'*'
        },
        values.len(),
    );
    for value in values {
        keyspec_string(out, value.as_str().expect("command tip"));
    }
}
fn spec(out: &mut Vec<u8>, value: &Value, ver: RespVersion) {
    match value {
        Value::String(s) => keyspec_string(out, s),
        Value::Number(n) => int(out, n.as_i64().unwrap()),
        Value::Array(values) => {
            count(
                out,
                if ver == RespVersion::Resp3 {
                    b'~'
                } else {
                    b'*'
                },
                values.len(),
            );
            for v in values {
                spec(out, v, ver);
            }
        }
        Value::Object(map) => {
            let resp3 = ver == RespVersion::Resp3;
            count(
                out,
                if resp3 { b'%' } else { b'*' },
                if resp3 { map.len() } else { map.len() * 2 },
            );
            for (k, v) in map {
                keyspec_string(out, k);
                if k == "flags" {
                    list(out, v, ver);
                } else {
                    spec(out, v, ver);
                }
            }
        }
        _ => unreachable!("command specification"),
    }
}
fn top() -> impl Iterator<Item = (&'static String, &'static Vec<Value>)> {
    catalog().iter().filter(|(name, _)| !name.contains('|'))
}
fn emit_info(name: &str, row: &[Value], out: &mut Vec<u8>, v: RespVersion) {
    count(out, b'*', 10);
    keyspec_string(out, row[0].as_str().unwrap());
    int(out, row[1].as_i64().unwrap());
    list(out, &row[2], v);
    for field in &row[3..6] {
        int(out, field.as_i64().unwrap());
    }
    list(out, &row[6], v);
    tips(out, &row[7], v);
    spec(out, &row[8], v);
    let prefix = format!("{name}|");
    let children = catalog()
        .range(prefix.clone()..)
        .take_while(|(k, _)| k.starts_with(&prefix));
    count(
        out,
        if v == RespVersion::Resp3 { b'~' } else { b'*' },
        children.clone().count(),
    );
    for (k, info) in children {
        emit_info(k, info, out, v);
    }
}
fn named(raw: &[u8]) -> Option<(&'static String, &'static Vec<Value>)> {
    let name = std::str::from_utf8(raw).ok()?.to_ascii_lowercase();
    catalog().get_key_value(&name)
}

pub(crate) fn acl_metadata(a: Args<'_>) -> Option<(&'static String, &'static Vec<Value>)> {
    let (name, row) = named(a.at(0))?;
    let child = a
        .get(1)
        .and_then(|sub| std::str::from_utf8(sub).ok())
        .and_then(|sub| catalog().get_key_value(&format!("{name}|{}", sub.to_ascii_lowercase())));
    Some(child.unwrap_or((name, row)))
}
pub(crate) fn acl_commands() -> &'static BTreeMap<String, Vec<Value>> {
    catalog()
}

pub(super) fn run(a: Args<'_>, out: &mut Vec<u8>, v: RespVersion) {
    let sub = a.get(1).unwrap_or(b"INFO");
    if sub.eq_ignore_ascii_case(b"DOCS") {
        documents(a, out, v);
    } else if sub.eq_ignore_ascii_case(b"HELP") {
        help(a, out);
    } else if sub.eq_ignore_ascii_case(b"COUNT") {
        if a.len() != 2 {
            resp::wrong_arity(out, b"command|count");
        } else {
            int(out, top().count() as i64);
        }
    } else if sub.eq_ignore_ascii_case(b"INFO") {
        if a.len() <= 2 {
            count(out, b'*', top().count());
            for (name, row) in top() {
                emit_info(name, row, out, v);
            }
        } else {
            count(out, b'*', a.len() - 2);
            for arg in a.tail(2) {
                if let Some((name, row)) = named(arg) {
                    emit_info(name, row, out, v);
                } else {
                    out.extend_from_slice(resp::nil(v));
                }
            }
        }
    } else if sub.eq_ignore_ascii_case(b"LIST") {
        let filtered = match a.len() {
            2 => None,
            5 if a.at(2).eq_ignore_ascii_case(b"FILTERBY") => Some((a.at(3), a.at(4))),
            _ => {
                resp::error(out, "-ERR syntax error");
                return;
            }
        };
        let mut names = Vec::new();
        for (key, row) in catalog() {
            let hit = match filtered {
                None => true,
                Some((k, p)) if k.eq_ignore_ascii_case(b"PATTERN") => {
                    super::scan::config_pattern_matches(p, key.as_bytes())
                }
                Some((k, p)) if k.eq_ignore_ascii_case(b"ACLCAT") => row[6]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|tag| tag.as_bytes()[1..].eq_ignore_ascii_case(p)),
                Some((k, p)) if k.eq_ignore_ascii_case(b"MODULE") => documentation()
                    .get(key)
                    .and_then(|doc| doc.get("module"))
                    .and_then(Value::as_str)
                    .is_some_and(|module| module.as_bytes().eq_ignore_ascii_case(p)),
                _ => {
                    resp::error(out, "-ERR syntax error");
                    return;
                }
            };
            if hit {
                names.push(row[0].as_str().unwrap());
            }
        }
        count(out, b'*', names.len());
        for name in names {
            keyspec_string(out, name);
        }
    } else if sub.eq_ignore_ascii_case(b"GETKEYS") || sub.eq_ignore_ascii_case(b"GETKEYSANDFLAGS") {
        if a.len() < 3 {
            resp::wrong_arity(
                out,
                if sub.eq_ignore_ascii_case(b"GETKEYS") {
                    b"command|getkeys"
                } else {
                    b"command|getkeysandflags"
                },
            );
            return;
        }
        if let Err(reason) = getkeys(a, out, v, sub.eq_ignore_ascii_case(b"GETKEYSANDFLAGS")) {
            resp::error(out, reason);
        }
    } else {
        resp::unknown_command(out, a);
    }
}
fn getkeys(
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    with_flags: bool,
) -> Result<(), &'static str> {
    let result = key_arguments(a, 2)?;
    count(out, b'*', result.len());
    for (key, flags) in result {
        if with_flags {
            count(out, b'*', 2);
        }
        item(out, Some(key), v);
        if with_flags {
            list(out, flags, v);
        }
    }
    Ok(())
}

pub(crate) fn key_arguments(
    a: Args<'_>,
    base: usize,
) -> Result<Vec<(&[u8], &'static Value)>, &'static str> {
    let (mut name, mut row) = named(a.at(base)).ok_or("-ERR Invalid command specified")?;
    if let Some(next) = a.get(base + 1).and_then(|b| std::str::from_utf8(b).ok())
        && let Some((sub, data)) =
            catalog().get_key_value(&format!("{name}|{}", next.to_ascii_lowercase()))
    {
        name = sub;
        row = data;
    }
    let specs = row[8].as_array().unwrap();
    if specs.is_empty() {
        return Err("-ERR The command has no key arguments");
    }
    let n = a.len() - base;
    let arity = row[1].as_i64().unwrap();
    if n < arity.unsigned_abs() as usize || arity > 0 && n != arity as usize {
        return Err("-ERR Invalid number of arguments specified for command");
    }
    if name == "migrate" {
        static FLAGS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
        let flags = FLAGS.get_or_init(|| serde_json::json!(["RW", "access", "delete"]));
        return Ok(super::migrate::keys(a, base)
            .into_iter()
            .map(|key| (key, flags))
            .collect());
    }
    let mut result = Vec::new();
    for rule in specs {
        let begin = &rule["begin_search"];
        let find = &rule["find_keys"];
        let from = &begin["spec"];
        let which = &find["spec"];
        let start = match begin["type"].as_str() {
            Some("index") => from["index"].as_u64().unwrap() as usize,
            Some("keyword") => {
                let word = from["keyword"].as_str().unwrap().as_bytes();
                let start = from["startfrom"].as_i64().unwrap_or(1);
                let found = if start >= 0 {
                    (start as usize..n).find(|i| a.at(base + i).eq_ignore_ascii_case(word))
                } else {
                    (0..n.saturating_add_signed(start as isize) + 1)
                        .rev()
                        .find(|i| a.at(base + i).eq_ignore_ascii_case(word))
                };
                let Some(i) = found else {
                    continue;
                };
                i + 1
            }
            _ => return Err("-ERR Invalid arguments specified for command"),
        };
        if start >= n {
            continue;
        }
        let step = which["keystep"].as_u64().unwrap_or(1) as usize;
        let (first, count_keys) = match find["type"].as_str() {
            Some("keynum") => {
                let idx = start + which["keynumidx"].as_u64().unwrap() as usize;
                let Some(amount) = a
                    .get(idx + base)
                    .and_then(|raw| std::str::from_utf8(raw).ok())
                    .and_then(|s| s.parse::<usize>().ok())
                else {
                    return Err("-ERR Invalid arguments specified for command");
                };
                (start + which["firstkey"].as_u64().unwrap() as usize, amount)
            }
            Some("range") => {
                let end = which["lastkey"].as_i64().unwrap();
                let limit = which["limit"].as_u64().unwrap_or(0) as usize;
                let count = if let Some(count) = (n - start).checked_div(limit) {
                    count
                } else if end < 0 {
                    n.saturating_add_signed((end + 1) as isize)
                        .saturating_sub(start)
                } else {
                    1 + end as usize
                };
                (start, count.div_ceil(step))
            }
            _ => return Err("-ERR Invalid arguments specified for command"),
        };
        if count_keys > n
            || count_keys > 0 && first.saturating_add((count_keys - 1).saturating_mul(step)) >= n
        {
            return Err("-ERR Invalid arguments specified for command");
        }
        for i in 0..count_keys {
            result.push((a.at(base + first + i * step), &rule["flags"]));
        }
    }
    if result.is_empty() && matches!(name.as_str(), "xread" | "xreadgroup") {
        return Err("-ERR Invalid arguments specified for command");
    }
    Ok(result)
}

pub(crate) fn replica_write(a: Args<'_>) -> bool {
    let verb = a.at(0);
    let metadata = if verb.eq_ignore_ascii_case(b"FUNCTION")
        || verb.eq_ignore_ascii_case(b"HIMPORT")
        || verb.eq_ignore_ascii_case(b"BLESS")
    {
        a.get(1).and_then(|sub| {
            let mut name = verb.to_vec();
            name.push(b'|');
            name.extend_from_slice(sub);
            named(&name)
        })
    } else {
        named(verb)
    };
    verb.eq_ignore_ascii_case(b"RESTORE")
        || verb.eq_ignore_ascii_case(b"EVAL")
        || verb.eq_ignore_ascii_case(b"EVALSHA")
        || verb.eq_ignore_ascii_case(b"FCALL")
        || metadata.is_some_and(|(_, row)| {
            row[2]
                .as_array()
                .is_some_and(|flags| flags.iter().any(|v| v == "write" || v == "may_replicate"))
        })
}

pub(crate) fn script_access(a: Args<'_>, readonly: bool) -> Result<bool, &'static str> {
    let (name, mut row) = named(a.at(0)).ok_or("-ERR Unknown Redis command called from script")?;
    let prefix = format!("{name}|");
    if catalog()
        .range(prefix.clone()..)
        .next()
        .is_some_and(|(key, _)| key.starts_with(&prefix))
    {
        let subcommand = a
            .get(1)
            .ok_or("-ERR Wrong number of args calling Redis command from script")?;
        let mut qualified = prefix.into_bytes();
        qualified.extend_from_slice(subcommand);
        row = named(&qualified)
            .ok_or("-ERR Unknown Redis command called from script")?
            .1;
    }
    let flags = row[2].as_array().expect("command flags");
    if flags.iter().any(|flag| flag == "noscript") {
        return Err("-ERR This Redis command is not allowed from script");
    }
    let write = flags
        .iter()
        .any(|flag| flag == "write" || flag == "may_replicate")
        || matches!(name.as_str(), "pfcount" | "publish" | "spublish");
    if readonly && write {
        return Err("-ERR Write commands are not allowed from read-only scripts.");
    }
    Ok(write)
}

/// Redis validates container and subcommand arity before mode admission.
pub(crate) fn validate_family(a: Args<'_>, out: &mut Vec<u8>) -> bool {
    if a.len() < 2 {
        resp::wrong_arity(out, a.at(0));
        return false;
    }
    let mut name = a.at(0).to_ascii_lowercase();
    name.push(b'|');
    name.extend(a.at(1).iter().map(u8::to_ascii_lowercase));
    // These arities are from the pinned Redis 8.12.0 inventory. Disabled
    // Cluster commands still receive their reference admission errors.
    let arity = match name.as_slice() {
        b"cluster|addslots" | b"cluster|delslots" | b"cluster|syncslots" | b"function|load"
        | b"function|restore" => -3,
        b"cluster|addslotsrange"
        | b"cluster|delslotsrange"
        | b"cluster|meet"
        | b"cluster|migration"
        | b"cluster|setslot"
        | b"cluster|slot-stats" => -4,
        b"cluster|failover" | b"cluster|reset" | b"function|flush" | b"function|list" => -2,
        b"cluster|count-failure-reports"
        | b"cluster|countkeysinslot"
        | b"cluster|forget"
        | b"cluster|keyslot"
        | b"cluster|replicas"
        | b"cluster|replicate"
        | b"cluster|set-config-epoch"
        | b"cluster|slaves"
        | b"function|delete" => 3,
        b"cluster|getkeysinslot" => 4,
        b"cluster|bumpepoch"
        | b"cluster|flushslots"
        | b"cluster|help"
        | b"cluster|info"
        | b"cluster|links"
        | b"cluster|myid"
        | b"cluster|myshardid"
        | b"cluster|nodes"
        | b"cluster|saveconfig"
        | b"cluster|shards"
        | b"cluster|slots"
        | b"function|dump"
        | b"function|help"
        | b"function|kill"
        | b"function|stats" => 2,
        _ => {
            resp::unknown_command(out, a);
            return false;
        }
    };
    if (arity > 0 && a.len() != arity as usize) || (arity < 0 && a.len() < (-arity) as usize) {
        resp::wrong_arity(out, &name);
        false
    } else {
        true
    }
}
