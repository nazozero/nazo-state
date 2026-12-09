//! Runtime query controls. Configuration is outside the persisted catalog and
//! is copied once per command, so catalog reloads and FLUSH do not reset it.
use super::{header, invalid};
use crate::{
    resp::{self, Args},
    resp_codec::RespVersion,
};
use nazo_state::native::search::QueryOptions;
use std::io;

const UNLIMITED: usize = 1 << 31;
#[derive(Clone, Copy)]
pub(crate) struct Settings {
    pub dialect: u8,
    pub scorer: &'static [u8],
    pub max_search: usize,
    pub max_aggregate: usize,
    pub max_groups: usize,
    pub cursor_idle: u64,
    pub cursor_limit: usize,
    pub tanh_factor: usize,
    pub min_prefix: usize,
    pub max_expansions: usize,
    pub min_stem: usize,
    pub min_phonetic: usize,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            dialect: 1,
            scorer: b"BM25STD",
            max_search: 1_000_000,
            max_aggregate: UNLIMITED,
            max_groups: 1_000_000,
            cursor_idle: 300_000,
            cursor_limit: 128,
            tanh_factor: 4,
            min_prefix: 2,
            max_expansions: 200,
            min_stem: 4,
            min_phonetic: 3,
        }
    }
}
const OPTIONS: &[(&[u8], &str)] = &[
    (
        b"MIN_PHONETIC_TERM_LEN",
        "Minimum word length to index as a phonetic token",
    ),
    (b"MINPREFIX", "Set the minimum prefix for expansions (`*`)"),
    (
        b"MINSTEMLEN",
        "Set the minimum word length to stem (default 4)",
    ),
    (
        b"MAXSEARCHRESULTS",
        "Maximum number of results from ft.search command",
    ),
    (
        b"MAXAGGREGATERESULTS",
        "Maximum number of results from ft.aggregate command",
    ),
    (
        b"MAX_AGGREGATE_GROUPS",
        "Maximum number of GROUPBY groups materialized by ft.aggregate command",
    ),
    (
        b"MAXEXPANSIONS",
        "Maximum prefix expansions to be used in a query",
    ),
    (
        b"MAXPREFIXEXPANSIONS",
        "Maximum prefix expansions to be used in a query",
    ),
    (
        b"WORKERS",
        "Query execution runs synchronously in the command's worker; no background query workers.",
    ),
    (
        b"DEFAULT_SCORER",
        "Default text relevance scoring function.",
    ),
    (
        b"CURSOR_MAX_IDLE",
        "Maximum idle time for a cursor in milliseconds.",
    ),
    (
        b"INDEX_CURSOR_LIMIT",
        "Maximum number of cursors for an index.",
    ),
    (
        b"DEFAULT_DIALECT",
        "Set RediSearch default dialect version through the lifetime of the server.",
    ),
    (
        b"BM25STD_TANH_FACTOR",
        "Positive integer dividing BM25STD scores before tanh normalization.",
    ),
];
fn integer(raw: &[u8], minimum: i64) -> io::Result<i64> {
    let number = std::str::from_utf8(raw)
        .ok()
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| invalid("SEARCH_PARSE_ARGS Could not convert argument to expected type"))?;
    if number < minimum {
        return Err(invalid(
            "SEARCH_PARSE_ARGS Value is outside acceptable bounds",
        ));
    }
    Ok(number)
}
impl Settings {
    pub(super) fn query(self, dialect: Option<u8>) -> QueryOptions {
        QueryOptions {
            scorer: nazo_state::native::search::Scorer::parse(self.scorer).unwrap_or_default(),
            dialect: dialect.unwrap_or(self.dialect),
            min_prefix: self.min_prefix,
            max_expansions: self.max_expansions,
            ..QueryOptions::default()
        }
    }
    pub(super) fn limit(self, offset: usize, count: usize, aggregate: bool) -> io::Result<()> {
        if offset > self.max_search {
            return Err(invalid(format!(
                "SEARCH_LIMIT_OVER OFFSET exceeds maximum of {}",
                self.max_search
            )));
        }
        let limit = if aggregate {
            self.max_aggregate
        } else {
            self.max_search
        };
        if count > limit {
            return Err(invalid(format!(
                "SEARCH_LIMIT_OVER LIMIT exceeds maximum of {limit}"
            )));
        }
        Ok(())
    }
    pub(crate) fn set(&mut self, name: &[u8], raw: &[u8]) -> io::Result<()> {
        match name.to_ascii_uppercase().as_slice() {
            b"DEFAULT_DIALECT" => {
                let value = integer(raw, 1)?;
                if value > 4 {
                    return Err(invalid(
                        "SEARCH_VALUE_BAD Default dialect version cannot be higher than 4",
                    ));
                }
                self.dialect = value as u8;
            }
            b"DEFAULT_SCORER" => {
                self.scorer = [
                    b"BM25STD".as_slice(),
                    b"BM25STD.NORM",
                    b"BM25STD.TANH",
                    b"DOCSCORE",
                ]
                .into_iter()
                .find(|s| *s == raw)
                .ok_or_else(|| invalid("SEARCH_VALUE_BAD Invalid default scorer value"))?;
            }
            b"MAXSEARCHRESULTS" | b"MAXAGGREGATERESULTS" => {
                let number = integer(raw, i64::MIN)?;
                let value = if number < 0 {
                    UNLIMITED
                } else {
                    (number as usize).min(UNLIMITED)
                };
                if name.eq_ignore_ascii_case(b"MAXSEARCHRESULTS") {
                    self.max_search = value;
                } else {
                    self.max_aggregate = value;
                }
            }
            b"MAX_AGGREGATE_GROUPS" => {
                let value = integer(raw, 1)? as usize;
                if value > 1 << 26 {
                    return Err(invalid(
                        "SEARCH_LIMIT_OVER Value exceeds maximum possible aggregate groups",
                    ));
                }
                self.max_groups = value;
            }
            b"CURSOR_MAX_IDLE" => self.cursor_idle = (integer(raw, 1)? as u64).min(u32::MAX as u64),
            b"INDEX_CURSOR_LIMIT" => self.cursor_limit = integer(raw, 0)? as usize,
            b"BM25STD_TANH_FACTOR" => {
                let value = integer(raw, 1)? as usize;
                if value > 10_000 {
                    return Err(invalid(
                        "SEARCH_LIMIT_OVER BM25STD_TANH_FACTOR must be between 1 and 10000 inclusive",
                    ));
                }
                self.tanh_factor = value;
            }
            b"MINPREFIX" => self.min_prefix = (integer(raw, 1)? as usize).min(u32::MAX as usize),
            b"MIN_PHONETIC_TERM_LEN" => {
                self.min_phonetic = u32::try_from(integer(raw, 1)?).map_err(|_| {
                    invalid("SEARCH_PARSE_ARGS Could not convert argument to expected type")
                })? as usize
            }
            b"MAXEXPANSIONS" | b"MAXPREFIXEXPANSIONS" => {
                self.max_expansions = (integer(raw, 1)? as usize).min(u32::MAX as usize)
            }
            b"MINSTEMLEN" => {
                let value = integer(raw, 1)? as usize;
                if value < 2 {
                    return Err(invalid(
                        "SEARCH_SYNTAX Minimum stem length cannot be lower than 2",
                    ));
                }
                if value > u32::MAX as usize {
                    return Err(invalid(
                        "SEARCH_PARSE_ARGS Could not convert argument to expected type",
                    ));
                }
                self.min_stem = value;
            }
            b"WORKERS" => {
                return Err(invalid(
                    "SEARCH_OPTION_NOT_MUTABLE Not modifiable at runtime: synchronous query execution",
                ));
            }
            _ => return Err(invalid("SEARCH_OPTION_INVALID Invalid option")),
        }
        Ok(())
    }
    fn value(self, name: &[u8]) -> Vec<u8> {
        let value = match name {
            b"DEFAULT_SCORER" => return self.scorer.to_vec(),
            b"DEFAULT_DIALECT" => self.dialect as usize,
            b"MAXSEARCHRESULTS" => self.max_search,
            b"MAXAGGREGATERESULTS" => self.max_aggregate,
            b"MAX_AGGREGATE_GROUPS" => self.max_groups,
            b"CURSOR_MAX_IDLE" => self.cursor_idle as usize,
            b"INDEX_CURSOR_LIMIT" => self.cursor_limit,
            b"BM25STD_TANH_FACTOR" => self.tanh_factor,
            b"MINPREFIX" => self.min_prefix,
            b"MAXEXPANSIONS" | b"MAXPREFIXEXPANSIONS" => self.max_expansions,
            b"MINSTEMLEN" => self.min_stem,
            b"MIN_PHONETIC_TERM_LEN" => self.min_phonetic,
            b"WORKERS" => 0,
            _ => unreachable!(),
        };
        if value == UNLIMITED && matches!(name, b"MAXSEARCHRESULTS" | b"MAXAGGREGATERESULTS") {
            b"unlimited".to_vec()
        } else {
            value.to_string().into_bytes()
        }
    }
}
pub(super) fn command(
    settings: &mut Settings,
    cache: Option<&nazo_state::native::search::order::Cache>,
    a: Args<'_>,
    v: RespVersion,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let Some(sub) = a.get(1) else {
        resp::wrong_arity(out, a.at(0));
        return Ok(());
    };
    if sub.eq_ignore_ascii_case(b"SET") {
        if a.len() < 3 {
            let mut name = a.at(0).to_vec();
            name.extend_from_slice(b"|SET");
            resp::wrong_arity(out, &name);
            return Ok(());
        }
        if !OPTIONS
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(a.at(2)))
        {
            return Err(invalid("SEARCH_OPTION_INVALID Invalid option"));
        }
        let value = a
            .get(3)
            .ok_or_else(|| invalid("SEARCH_PARSE_ARGS Expected an argument, but none provided"))?;
        let mut next = *settings;
        next.set(a.at(2), value)?;
        if a.at(2).eq_ignore_ascii_case(b"MINSTEMLEN")
            || a.at(2).eq_ignore_ascii_case(b"MIN_PHONETIC_TERM_LEN")
        {
            cache
                .ok_or_else(|| invalid("ERR search indexing configuration is unavailable"))?
                .set_indexing_options(nazo_state::native::search::IndexingOptions {
                    min_stem: next.min_stem as u32,
                    min_phonetic: next.min_phonetic as u32,
                })?;
        }
        *settings = next;
        out.extend_from_slice(if a.len() > 4 {
            b"+EXCESSARGS\r\n"
        } else {
            resp::OK
        });
    } else if sub.eq_ignore_ascii_case(b"GET") || sub.eq_ignore_ascii_case(b"HELP") {
        if a.len() < 3 {
            let mut name = a.at(0).to_vec();
            name.push(b'|');
            name.extend_from_slice(sub);
            resp::wrong_arity(out, &name);
            return Ok(());
        }
        let wanted = a.at(2);
        let rows: Vec<_> = OPTIONS
            .iter()
            .filter(|(name, _)| wanted == b"*" || wanted.eq_ignore_ascii_case(name))
            .collect();
        let modern = v == RespVersion::Resp3;
        let help = sub.eq_ignore_ascii_case(b"HELP");
        header(out, if modern { b'%' } else { b'*' }, rows.len());
        for (name, description) in rows {
            if !modern {
                header(out, b'*', if help { 5 } else { 2 });
            }
            simple(out, name);
            if help {
                if modern {
                    header(out, b'%', 2);
                }
                simple(out, b"Description");
                simple(out, description.as_bytes());
                simple(out, b"Value");
            }
            resp::bulk(out, Some(&settings.value(name)));
        }
    } else {
        return Err(invalid(format!(
            "ERR unknown subcommand '{}'. Try {} HELP.",
            String::from_utf8_lossy(sub),
            String::from_utf8_lossy(a.at(0)).to_ascii_uppercase()
        )));
    }
    Ok(())
}
fn simple(out: &mut Vec<u8>, value: &[u8]) {
    out.push(b'+');
    out.extend_from_slice(value);
    out.extend_from_slice(b"\r\n");
}
