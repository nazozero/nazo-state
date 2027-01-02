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
    let reply = super::Aggregate::new(out, if resp3 { b'%' } else { b'*' });
    let mut size = 0;
    let mut emit = |row: &Metadata| {
        keyspec_string(reply.out, row.display);
        row.document(reply.out, resp3);
        size += if resp3 { 1 } else { 2 };
        reply.out.len() - start <= resp::MAX_FRAME
    };
    let complete = if a.len() == 2 {
        top().all(&mut emit)
    } else {
        a.tail(2).filter_map(named).all(emit)
    };
    if !complete || reply.finish(size).is_err() {
        out.truncate(start);
        resp::error(out, "-ERR array reply exceeds service limit");
    }
}

fn help(a: Args<'_>, out: &mut Vec<u8>) {
    if a.len() != 2 {
        resp::wrong_arity(out, b"command|help");
        return;
    }
    let lines = [
        "COMMAND <subcommand> [<arg> [value] [opt] ...]. Available forms:",
        "(no subcommand)",
        "    Inspect the command catalog.",
        "COUNT",
        "    Count registered commands.",
        "LIST",
        "    List command names known to this server.",
        "INFO [<command-name> ...]",
        "    Inspect metadata for the named commands.",
        "    To inspect the complete catalog,",
        "    omit the command names.",
        "DOCS [<command-name> ...]",
        "    Read usage details for the named commands.",
        "    To inspect the complete catalog,",
        "    omit the command names.",
        "GETKEYS <full-command>",
        "    Extract key arguments from a command invocation.",
        "GETKEYSANDFLAGS <full-command>",
        "    List key arguments together with their access modes.",
        "HELP",
        "    Show available subcommands.",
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
            resp::map_header(out, map.len(), ver);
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

fn list_matching(out: &mut Vec<u8>, matches: impl Fn(&Metadata) -> bool) {
    let start = out.len();
    let reply = super::Aggregate::new(out, b'*');
    let mut count = 0;
    for name in metadata::names().iter().filter(|row| matches(row)) {
        keyspec_string(reply.out, name.display);
        count += 1;
    }
    if reply.finish(count).is_err() {
        out.truncate(start);
        resp::error(out, "-ERR array reply exceeds service limit");
    }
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
        if a.len() == 2 {
            let rows = metadata::names();
            count(out, b'*', rows.len());
            for row in rows {
                keyspec_string(out, row.display);
            }
        } else if a.len() == 5 && a.at(2).eq_ignore_ascii_case(b"FILTERBY") {
            let (kind, value) = (a.at(3), a.at(4));
            if kind.eq_ignore_ascii_case(b"PATTERN") {
                let matches = super::scan::config_pattern(value);
                list_matching(out, |row| matches(row.lookup.as_bytes()));
            } else if kind.eq_ignore_ascii_case(b"ACLCAT") {
                list_matching(out, |row| {
                    row.details()
                        .categories()
                        .iter()
                        .any(|tag| tag.as_bytes()[1..].eq_ignore_ascii_case(value))
                });
            } else if kind.eq_ignore_ascii_case(b"MODULE") {
                list_matching(out, |row| {
                    row.details()
                        .module()
                        .is_some_and(|module| module.as_bytes().eq_ignore_ascii_case(value))
                });
            } else {
                resp::error(out, "-ERR syntax error");
            }
        } else {
            resp::error(out, "-ERR syntax error");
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
    let result = collect_keys::<false>(a, 2).map_err(|error| match error {
        "-ERR wrong number of key-value pairs" | "-ERR invalid numkeys value" => {
            "-ERR Invalid arguments specified for command"
        }
        _ => error,
    })?;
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

#[cfg(feature = "replication")]
pub(crate) fn key_arguments(
    a: Args<'_>,
    base: usize,
) -> Result<Vec<(&[u8], &'static Value)>, &'static str> {
    collect_keys::<true>(a, base)
}

fn collect_keys<const EXECUTION: bool>(
    a: Args<'_>,
    base: usize,
) -> Result<Vec<(&[u8], &'static Value)>, &'static str> {
    let metadata = metadata::resolve(a.skip(base))
        .map(|(_, metadata)| metadata)
        .ok_or("-ERR Invalid command specified")?;
    if metadata.details().specs().as_array().unwrap().is_empty()
        && !(EXECUTION && metadata.lookup == "ft.mget")
    {
        return Err("-ERR The command has no key arguments");
    }
    let mut result = Vec::new();
    let append = |key, flags| {
        result.push((key, flags));
        Ok(())
    };
    if EXECUTION {
        visit_keys(a, base, metadata, append)?;
    } else {
        visit_key_spec::<false>(a, base, metadata, append)?;
    }
    Ok(result)
}

/// Walk the actual data keys for ACL, routing, and scoped execution.
pub(crate) fn visit_keys<'a>(
    a: Args<'a>,
    base: usize,
    metadata: &'static Metadata,
    visit: impl FnMut(&'a [u8], &'static Value) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    visit_key_spec::<true>(a, base, metadata, visit)
}

// The caller owns validation and error timing. EXEC can safely clip malformed
// counted ranges to the available arguments while the catalog rejects them.
pub(crate) fn key_range(
    args: Args<'_>,
    first: usize,
    count: usize,
    step: usize,
) -> impl Iterator<Item = &[u8]> {
    args.tail(first).step_by(step).take(count)
}

fn visit_key_spec<'a, const EXECUTION: bool>(
    a: Args<'a>,
    base: usize,
    metadata: &'static Metadata,
    mut visit: impl FnMut(&'a [u8], &'static Value) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    let name = metadata.lookup;
    let specs = metadata.details().specs().as_array().unwrap();
    let n = a.len() - base;
    if !metadata.accepts_arity(n) {
        return Err("-ERR Invalid number of arguments specified for command");
    }
    if !EXECUTION && matches!(name, "ft.get" | "ft.del") && n < 3 {
        return Err("-ERR Invalid arguments specified for command");
    }
    // Redis 8.12 advertises FT.GET as RW and FT.MGET as keyless. The
    // native readers actually access the document keys without modifying them.
    // Keep public COMMAND metadata/queue admission intact, but enforce the
    // real key scope consistently across ACL, routing, EXEC and Lua.
    if EXECUTION && matches!(name, "ft.get" | "ft.mget") {
        if n < 3 || (name == "ft.get" && n != 3) {
            return Err("-ERR Invalid number of arguments specified for command");
        }
        static READ_FLAGS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
        let flags = READ_FLAGS.get_or_init(|| serde_json::json!(["RO", "access"]));
        for index in 2..n {
            visit(a.at(base + index), flags)?;
        }
        return Ok(());
    }
    if name == "migrate" {
        static FLAGS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
        let flags = FLAGS.get_or_init(|| serde_json::json!(["RW", "access", "delete"]));
        for key in super::migrate::keys(a, base) {
            visit(key, flags)?;
        }
        return Ok(());
    }
    if matches!(name, "sort" | "sort_ro") {
        let args = a.skip(base);
        let (options, _) = super::sort::parse_options(args, args.at(0), |_, _| Ok(()))
            .map_err(|_| "-ERR Invalid arguments specified for command")?;
        visit(args.at(1), &specs[0]["flags"])?;
        if let Some(destination) = options.destination {
            visit(destination, &specs[2]["flags"])?;
        }
        return Ok(());
    }
    if matches!(name, "xread" | "xreadgroup") {
        let args = a.skip(base);
        let req = if name == "xreadgroup" {
            super::stream_request::<true>(args)
        } else {
            super::stream_request::<false>(args)
        }
        .map_err(|_| "-ERR Invalid arguments specified for command")?;
        for key in req.streams.keys() {
            visit(key, &specs[0]["flags"])?;
        }
        return Ok(());
    }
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
                let amount = if name == "msetex" {
                    // Reuse the same counted-pair parse as EXEC and the native command.
                    crate::engine::multi_set::count(a.skip(base))?
                } else if EXECUTION
                    && matches!(
                        name,
                        "zunion"
                            | "zinter"
                            | "zdiff"
                            | "zunionstore"
                            | "zinterstore"
                            | "zdiffstore"
                            | "zintercard"
                    )
                {
                    super::multi_sorted::input_count(name.as_bytes(), a.skip(base), idx)
                        .map_err(|_| "-ERR Invalid arguments specified for command")?
                } else {
                    a.get(idx + base)
                        .and_then(|raw| std::str::from_utf8(raw).ok())
                        .and_then(|s| s.parse::<usize>().ok())
                        .ok_or("-ERR Invalid arguments specified for command")?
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
        if count_keys > 0 {
            for key in key_range(a, base + first, count_keys, step) {
                visit(key, &rule["flags"])?;
            }
        }
    }
    Ok(())
}

#[cfg(feature = "replication")]
pub(crate) fn replica_write(a: Args<'_>) -> bool {
    metadata::resolve(a).is_some_and(|(_, row)| row.writes)
}

/// Redis validates container and subcommand arity before mode admission.
pub(crate) fn validate_family(a: Args<'_>, out: &mut Vec<u8>) -> bool {
    validate_known_family(a, out, metadata::resolve(a).map(|(_, row)| row))
}

pub(crate) fn validate_known_family(
    a: Args<'_>,
    out: &mut Vec<u8>,
    row: Option<&Metadata>,
) -> bool {
    if a.len() < 2 {
        resp::wrong_arity(out, a.at(0));
        return false;
    }
    let Some(metadata) = row.filter(|row| row.lookup.contains('|')) else {
        resp::unknown_command(out, a);
        return false;
    };
    if !metadata.accepts_arity(a.len()) {
        resp::wrong_arity(out, metadata.lookup.as_bytes());
        false
    } else {
        true
    }
}

#[cfg(test)]
#[path = "../../tests/unit/commands/catalog/family_arity_tests.rs"]
mod family_arity_tests;
