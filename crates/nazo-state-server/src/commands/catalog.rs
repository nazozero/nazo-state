//! Introspection reads the same compiled identities as command admission.
//! Detailed key rules are decoded once per distinct rule, only when used.
use super::{
    Args, RespVersion, count, int, item,
    metadata::{self, Metadata},
    resp,
};
use serde_json::Value;

fn documents(a: Args<'_>, out: &mut Vec<u8>, ver: RespVersion) {
    let resp3 = ver == RespVersion::Resp3;
    let start = out.len();
    let size = if a.len() == 2 {
        top().count()
    } else {
        a.tail(2).filter_map(named).count()
    };
    count(
        out,
        if resp3 { b'%' } else { b'*' },
        size * if resp3 { 1 } else { 2 },
    );
    let mut emit = |row: &Metadata| {
        keyspec_string(out, row.display);
        row.document(out, resp3);
        if out.len() - start > resp::MAX_FRAME {
            out.truncate(start);
            resp::error(out, "-ERR array reply exceeds service limit");
            return false;
        }
        true
    };
    if a.len() == 2 {
        for row in top() {
            if !emit(row) {
                return;
            }
        }
    } else {
        for row in a.tail(2).filter_map(named) {
            if !emit(row) {
                return;
            }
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
fn top() -> impl Iterator<Item = &'static Metadata> {
    metadata::names()
        .iter()
        .filter(|row| !row.lookup.contains('|'))
}
fn emit_info(row: &Metadata, out: &mut Vec<u8>, v: RespVersion) {
    let detail = row.details();
    let set = if v == RespVersion::Resp3 { b'~' } else { b'*' };
    count(out, b'*', 10);
    keyspec_string(out, row.display);
    int(out, row.arity);
    let strings = |out: &mut Vec<u8>, fields: &[&str]| {
        count(out, set, fields.len());
        for field in fields {
            out.push(b'+');
            resp::error(out, field);
        }
    };
    strings(out, detail.flags());
    for pos in detail.positions {
        int(out, pos.into());
    }
    strings(out, detail.categories());
    count(out, set, detail.tips().len());
    for tip in detail.tips() {
        keyspec_string(out, tip);
    }
    spec(out, detail.specs(), v);
    let children = &metadata::names()[detail.children()];
    count(out, set, children.len());
    for child in children {
        emit_info(child, out, v);
    }
}
fn named(raw: &[u8]) -> Option<&'static Metadata> {
    metadata::named(raw).map(|(_, row)| row)
}

pub(crate) fn acl_metadata(a: Args<'_>) -> Option<(&'static str, &'static Metadata)> {
    let (_, row) = metadata::resolve(a)?;
    Some((row.lookup, row))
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
            for row in top() {
                emit_info(row, out, v);
            }
        } else {
            count(out, b'*', a.len() - 2);
            for arg in a.tail(2) {
                if let Some(row) = named(arg) {
                    emit_info(row, out, v);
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
        for row in metadata::names() {
            let key = row.lookup;
            let hit = match filtered {
                None => true,
                Some((k, p)) if k.eq_ignore_ascii_case(b"PATTERN") => {
                    super::scan::config_pattern_matches(p, key.as_bytes())
                }
                Some((k, p)) if k.eq_ignore_ascii_case(b"ACLCAT") => row
                    .details()
                    .categories()
                    .iter()
                    .any(|tag| tag.as_bytes()[1..].eq_ignore_ascii_case(p)),
                Some((k, p)) if k.eq_ignore_ascii_case(b"MODULE") => row
                    .details()
                    .module()
                    .is_some_and(|module| module.as_bytes().eq_ignore_ascii_case(p)),
                _ => {
                    resp::error(out, "-ERR syntax error");
                    return;
                }
            };
            if hit {
                names.push(row.display);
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
    let (_, metadata) =
        super::metadata::named(a.at(base)).ok_or("-ERR Invalid command specified")?;
    let metadata = a
        .get(base + 1)
        .and_then(|sub| super::metadata::child(metadata, sub))
        .map_or(metadata, |(_, metadata)| metadata);
    let name = metadata.lookup;
    let specs = metadata.details().specs().as_array().unwrap();
    if specs.is_empty() {
        return Err("-ERR The command has no key arguments");
    }
    let n = a.len() - base;
    let arity = metadata.arity;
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
    if result.is_empty() && matches!(name, "xread" | "xreadgroup") {
        return Err("-ERR Invalid arguments specified for command");
    }
    Ok(result)
}

pub(crate) fn replica_write(a: Args<'_>) -> bool {
    let verb = a.at(0);
    let metadata = super::metadata::named(verb).and_then(|(_, metadata)| {
        if verb.eq_ignore_ascii_case(b"HIMPORT") || verb.eq_ignore_ascii_case(b"BLESS") {
            a.get(1)
                .and_then(|sub| super::metadata::child(metadata, sub))
                .map(|(_, metadata)| metadata)
        } else {
            Some(metadata)
        }
    });
    verb.eq_ignore_ascii_case(b"RESTORE") || metadata.is_some_and(|metadata| metadata.writes)
}

/// Redis validates container and subcommand arity before mode admission.
pub(crate) fn validate_family(a: Args<'_>, out: &mut Vec<u8>) -> bool {
    if a.len() < 2 {
        resp::wrong_arity(out, a.at(0));
        return false;
    }
    let Some((_, metadata)) = super::metadata::named(a.at(0))
        .and_then(|(_, family)| super::metadata::child(family, a.at(1)))
    else {
        resp::unknown_command(out, a);
        return false;
    };
    let arity = metadata.arity;
    if (arity > 0 && a.len() != arity as usize) || (arity < 0 && a.len() < (-arity) as usize) {
        resp::wrong_arity(out, metadata.lookup.as_bytes());
        false
    } else {
        true
    }
}

#[cfg(test)]
#[path = "../../tests/unit/commands/catalog/family_arity_tests.rs"]
mod family_arity_tests;
