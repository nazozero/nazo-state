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
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TimeoutPolicy {
    Return,
    ReturnStrict,
    Fail,
}
impl TimeoutPolicy {
    // Both partial-result modes share the local query policy. Preserve the
    // configured spelling for GET and keep storage failures separate.
    pub(super) fn exhausted(self) -> io::Result<()> {
        match self {
            Self::Return | Self::ReturnStrict => Ok(()),
            Self::Fail => Err(invalid("SEARCH_TIMEOUT Timeout limit was reached")),
        }
    }
    fn parse(raw: &[u8]) -> Option<Self> {
        [Self::Return, Self::ReturnStrict, Self::Fail]
            .into_iter()
            .find(|option| raw.eq_ignore_ascii_case(option.bytes()))
    }
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Return => b"return",
            Self::ReturnStrict => b"return-strict",
            Self::Fail => b"fail",
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Settings {
    pub dialect: u8,
    pub scorer: super::query::Scoring,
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
    pub timeout: u64,
    pub on_timeout: TimeoutPolicy,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            dialect: 1,
            scorer: super::query::Scoring::DEFAULT,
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
            timeout: 500,
            on_timeout: TimeoutPolicy::Return,
        }
    }
}
const OPTIONS: &[(&[u8], &str)] = &[
    (
        b"TIMEOUT",
        "Query budget in milliseconds. Zero removes the deadline.",
    ),
    (
        b"ON_TIMEOUT",
        "Choose partial output or an error on timeout.",
    ),
    (
        b"MIN_PHONETIC_TERM_LEN",
        "Shortest token eligible for phonetic indexing.",
    ),
    (
        b"MINPREFIX",
        "Shortest prefix eligible for wildcard expansion.",
    ),
    (
        b"MINSTEMLEN",
        "Shortest token eligible for stemming, normally four characters.",
    ),
    (b"MAXSEARCHRESULTS", "Result limit for FT.SEARCH."),
    (b"MAXAGGREGATERESULTS", "Result limit for FT.AGGREGATE."),
    (
        b"MAX_AGGREGATE_GROUPS",
        "Group limit for FT.AGGREGATE GROUPBY.",
    ),
    (
        b"MAXEXPANSIONS",
        "Expansion limit for a single query prefix.",
    ),
    (
        b"MAXPREFIXEXPANSIONS",
        "Expansion limit for a single query prefix.",
    ),
    (b"WORKERS", "Queries run on the calling worker."),
    (
        b"DEFAULT_SCORER",
        "Scoring method used when none is specified.",
    ),
    (
        b"CURSOR_MAX_IDLE",
        "Cursor inactivity limit in milliseconds.",
    ),
    (b"INDEX_CURSOR_LIMIT", "Cursor quota per index."),
    (
        b"DEFAULT_DIALECT",
        "Query dialect used when the request omits DIALECT.",
    ),
    (
        b"BM25STD_TANH_FACTOR",
        "Divisor applied to BM25STD scores before tanh normalization.",
    ),
];
const MODERN_OPTIONS: &[(&[u8], &[u8])] = &[
    (b"search-default-dialect", b"DEFAULT_DIALECT"),
    (b"search-default-scorer", b"DEFAULT_SCORER"),
    (b"search-max-search-results", b"MAXSEARCHRESULTS"),
    (b"search-max-aggregate-results", b"MAXAGGREGATERESULTS"),
    (b"search-max-aggregate-groups", b"MAX_AGGREGATE_GROUPS"),
    (b"search-cursor-max-idle", b"CURSOR_MAX_IDLE"),
    (b"search-index-cursor-limit", b"INDEX_CURSOR_LIMIT"),
    (b"search-bm25std-tanh-factor", b"BM25STD_TANH_FACTOR"),
    (b"search-min-prefix", b"MINPREFIX"),
    (b"search-max-prefix-expansions", b"MAXPREFIXEXPANSIONS"),
    (b"search-min-stem-len", b"MINSTEMLEN"),
    (b"search-min-phonetic-term-len", b"MIN_PHONETIC_TERM_LEN"),
    (b"search-workers", b"WORKERS"),
    (b"search-timeout", b"TIMEOUT"),
    (b"search-on-timeout", b"ON_TIMEOUT"),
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
    pub(crate) fn modern_rows(self) -> Vec<(&'static [u8], Vec<u8>)> {
        MODERN_OPTIONS
            .iter()
            .map(|&(name, legacy)| {
                let value = match legacy {
                    b"MAXSEARCHRESULTS" => self.max_search.to_string().into_bytes(),
                    b"MAXAGGREGATERESULTS" => self.max_aggregate.to_string().into_bytes(),
                    _ => self.value(legacy),
                };
                (name, value)
            })
            .collect()
    }
    pub(crate) fn modern_set(&mut self, name: &[u8], value: &[u8]) -> Option<Result<(), String>> {
        let &(_, legacy) = MODERN_OPTIONS
            .iter()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(name))?;
        Some((|| {
            if legacy == b"ON_TIMEOUT" {
                self.on_timeout = TimeoutPolicy::parse(value).ok_or_else(|| {
                    "argument(s) must be one of the following: return, fail, return-strict"
                        .to_owned()
                })?;
                return Ok(());
            }
            let number = if legacy != b"DEFAULT_SCORER" {
                use nazo_state::Codec;
                let number = nazo_state::DecimalI64::decode(value)
                    .map_err(|_| "argument couldn't be parsed into an integer".to_owned())?;
                let (minimum, maximum) = match legacy {
                    b"DEFAULT_DIALECT" => (1, 4),
                    b"MAXSEARCHRESULTS" | b"MAXAGGREGATERESULTS" => (i64::MIN, i64::MAX),
                    b"MAX_AGGREGATE_GROUPS" => (1, 1 << 26),
                    b"BM25STD_TANH_FACTOR" => (1, 10_000),
                    b"MINSTEMLEN" => (2, u32::MAX as i64),
                    b"TIMEOUT" | b"INDEX_CURSOR_LIMIT" | b"WORKERS" => (0, i64::MAX),
                    _ => (1, i64::MAX),
                };
                if !(minimum..=maximum).contains(&number) {
                    return Err(format!(
                        "argument must be between {minimum} and {maximum} inclusive"
                    ));
                }
                if legacy == b"MIN_PHONETIC_TERM_LEN" {
                    self.min_phonetic = usize::try_from(number)
                        .map_err(|_| "argument couldn't be parsed into an integer".to_owned())?;
                    return Ok(());
                }
                Some(number)
            } else {
                None
            };
            self.apply(legacy, value, number).map_err(|error| {
                let message = error.to_string();
                message
                    .split_once(' ')
                    .map_or(message.clone(), |(_, detail)| detail.to_owned())
            })
        })())
    }
    pub(super) fn deadline(
        self,
        start: std::time::Instant,
        requested: Option<u64>,
    ) -> Option<std::time::Instant> {
        let timeout = requested.unwrap_or(self.timeout);
        if timeout == 0 {
            None
        } else {
            start.checked_add(std::time::Duration::from_millis(timeout))
        }
    }

    pub(super) fn query(self, dialect: Option<u8>) -> QueryOptions {
        QueryOptions {
            scorer: self.scorer.base,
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
        self.apply(&name.to_ascii_uppercase(), raw, None)
    }

    fn apply(&mut self, name: &[u8], raw: &[u8], number: Option<i64>) -> io::Result<()> {
        let parse = |min| number.map_or_else(|| integer(raw, min), Ok);
        match name {
            b"TIMEOUT" => self.timeout = parse(0)? as u64,
            b"ON_TIMEOUT" => {
                self.on_timeout = TimeoutPolicy::parse(raw)
                    .ok_or_else(|| invalid("SEARCH_VALUE_BAD Invalid ON_TIMEOUT value"))?;
            }
            b"DEFAULT_DIALECT" => {
                let value = parse(1)?;
                if value > 4 {
                    return Err(invalid(
                        "SEARCH_VALUE_BAD Default dialect version cannot be higher than 4",
                    ));
                }
                self.dialect = value as u8;
            }
            b"DEFAULT_SCORER" => {
                self.scorer = super::query::Scoring::parse(raw)
                    .ok()
                    .filter(|s| s.name == raw)
                    .ok_or_else(|| invalid("SEARCH_VALUE_BAD Invalid default scorer value"))?;
            }
            b"MAXSEARCHRESULTS" | b"MAXAGGREGATERESULTS" => {
                let number = parse(i64::MIN)?;
                let value = if number < 0 {
                    UNLIMITED
                } else {
                    number.min(UNLIMITED as i64) as usize
                };
                if name.eq_ignore_ascii_case(b"MAXSEARCHRESULTS") {
                    self.max_search = value;
                } else {
                    self.max_aggregate = value;
                }
            }
            b"MAX_AGGREGATE_GROUPS" => {
                let value = parse(1)?;
                if value > 1 << 26 {
                    return Err(invalid(
                        "SEARCH_LIMIT_OVER Value exceeds maximum possible aggregate groups",
                    ));
                }
                self.max_groups = value as usize;
            }
            b"CURSOR_MAX_IDLE" => self.cursor_idle = (parse(1)? as u64).min(u32::MAX as u64),
            b"INDEX_CURSOR_LIMIT" => {
                self.cursor_limit = usize::try_from(parse(0)?)
                    .map_err(|_| invalid("SEARCH_PARSE_ARGS Value is outside acceptable bounds"))?
            }
            b"BM25STD_TANH_FACTOR" => {
                let value = parse(1)?;
                if value > 10_000 {
                    return Err(invalid(
                        "SEARCH_LIMIT_OVER BM25STD_TANH_FACTOR must be between 1 and 10000 inclusive",
                    ));
                }
                self.tanh_factor = value as usize;
            }
            b"MINPREFIX" => self.min_prefix = parse(1)?.min(i64::from(u32::MAX)) as usize,
            b"MIN_PHONETIC_TERM_LEN" => {
                self.min_phonetic = u32::try_from(parse(1)?).map_err(|_| {
                    invalid("SEARCH_PARSE_ARGS Could not convert argument to expected type")
                })? as usize
            }
            b"MAXEXPANSIONS" | b"MAXPREFIXEXPANSIONS" => {
                self.max_expansions = parse(1)?.min(i64::from(u32::MAX)) as usize
            }
            b"MINSTEMLEN" => {
                let value = parse(1)?;
                if value < 2 {
                    return Err(invalid(
                        "SEARCH_SYNTAX Minimum stem length cannot be lower than 2",
                    ));
                }
                if value > i64::from(u32::MAX) {
                    return Err(invalid(
                        "SEARCH_PARSE_ARGS Could not convert argument to expected type",
                    ));
                }
                self.min_stem = value as usize;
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
            b"TIMEOUT" => return self.timeout.to_string().into_bytes(),
            b"ON_TIMEOUT" => return self.on_timeout.bytes().to_vec(),
            b"DEFAULT_SCORER" => return self.scorer.name.to_vec(),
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
                    min_phonetic: next.min_phonetic.min(u32::MAX as usize) as u32,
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
