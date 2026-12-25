//! Dictionary mutations and language queries operate on indexed term postings.
use super::{
    Cursor,
    catalog::{Dictionaries, State},
    header, invalid, query,
};
use crate::commands::CommandBudget as _;
use crate::{
    engine::Engine,
    resp::{self, Args, bulk, int},
    resp_codec::RespVersion,
};
use nazo_state::native::search::SearchIndex;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

pub(super) fn dictionary(
    db: &impl Engine,
    a: Args<'_>,
    v: RespVersion,
    state: &mut State,
    out: &mut Vec<u8>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<bool> {
    let op = a.at(0);
    let add = op.eq_ignore_ascii_case(b"FT.DICTADD");
    let del = op.eq_ignore_ascii_case(b"FT.DICTDEL");
    let dump = op.eq_ignore_ascii_case(b"FT.DICTDUMP");
    if !(add || del || dump) {
        return Ok(false);
    }
    if (dump && a.len() != 2) || (!dump && a.len() < 3) {
        resp::wrong_arity(out, op);
        return Ok(true);
    }
    let name = a.at(1);
    if dump {
        let words = state.dictionaries.get(name);
        super::check_name_reply(
            words.into_iter().flatten().map(Vec::as_slice),
            words.map_or(0, BTreeSet::len),
            execution.budget,
            false,
        )?;
        #[cfg(feature = "lua")]
        if let Some(emit) = execution.sink.as_deref_mut() {
            let words: Vec<_> = words
                .into_iter()
                .flatten()
                .map(|word| Some(word.as_slice()))
                .collect();
            emit(out, crate::engine::ReadReply::Set(&words));
            return Ok(true);
        }
        header(
            out,
            if v == RespVersion::Resp3 { b'~' } else { b'*' },
            words.map_or(0, BTreeSet::len),
        );
        if let Some(words) = words {
            for word in words {
                bulk(out, Some(word));
            }
        }
    } else {
        if let Some(max_bytes) = execution.budget.max_value_bytes() {
            let bytes = state
                .dictionaries
                .iter()
                .fold(0usize, |total, (name, words)| {
                    words
                        .iter()
                        .fold(total.saturating_add(name.len() + 32), |sum, word| {
                            sum.saturating_add(word.len() + 32)
                        })
                });
            let bytes = a
                .tail(1)
                .fold(bytes, |sum, term| sum.saturating_add(term.len() + 32));
            if bytes > max_bytes {
                return Err(invalid("ERR script dictionary exceeds work budget"));
            }
        }
        let mut dictionaries = state.dictionaries.clone();
        let dict = dictionaries.entry(name.to_vec()).or_default();
        let mut changed = 0;
        for word in a.tail(2) {
            if word.len() > 4096 {
                return Err(invalid("ERR dictionary term exceeds limit"));
            }
            changed += usize::from(if add {
                dict.insert(word.to_vec())
            } else {
                dict.remove(word)
            });
        }
        if dict.is_empty() {
            dictionaries.remove(name);
        }
        let aliases = state.aliases.clone();
        state.save(
            db,
            None,
            None,
            &aliases,
            super::catalog::SaveOptions {
                dictionaries: Some(&dictionaries),
                scan: super::catalog::Scan::Skip,
                scan_limits: execution
                    .budget
                    .collection_work()
                    .zip(execution.budget.max_value_bytes()),
                ..Default::default()
            },
        )?;
        state.dictionaries = dictionaries;
        #[cfg(feature = "lua")]
        if let Some(emit) = execution.sink.as_deref_mut() {
            emit(out, crate::engine::ReadReply::Integer(changed as i64));
            return Ok(true);
        }
        int(out, changed as i64);
    }
    Ok(true)
}
pub(crate) type SynonymRows<'a> = BTreeMap<&'a [u8], Vec<&'a [u8]>>;

pub(super) fn syndump(
    index: &SearchIndex,
    v: RespVersion,
    out: &mut Vec<u8>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    let mut terms = SynonymRows::new();
    let mut work = 0usize;
    let mut bytes = 0usize;
    for (group, members) in &index.schema().synonyms {
        for word in members {
            if let Some(limits) = execution.budget.reply_limits() {
                work = work.saturating_add(1);
                bytes = bytes.saturating_add(group.len() + word.len() + 32);
                if work >= limits.nodes || bytes > limits.frame_bytes {
                    return Err(invalid("ERR command reply exceeds budget"));
                }
            }
            terms.entry(word).or_default().push(group);
        }
    }
    #[cfg(feature = "lua")]
    if let Some(emit) = execution.sink.as_deref_mut() {
        emit(out, crate::engine::ReadReply::SearchSynonyms(&terms));
        return Ok(());
    }
    wire_synonyms(&terms, v, out);
    Ok(())
}

pub(crate) fn wire_synonyms(terms: &SynonymRows<'_>, v: RespVersion, out: &mut Vec<u8>) {
    header(
        out,
        if v == RespVersion::Resp3 { b'%' } else { b'*' },
        terms.len() * if v == RespVersion::Resp3 { 1 } else { 2 },
    );
    for (term, groups) in terms {
        bulk(out, Some(term));
        header(out, b'*', groups.len());
        for group in groups {
            bulk(out, Some(group));
        }
    }
}

fn distance(a: &[char], b: &[char], limit: usize) -> usize {
    if a.len().abs_diff(b.len()) > limit {
        return limit + 1;
    }
    let mut old = (0..=b.len()).collect::<Vec<_>>();
    let mut prior = old.clone();
    let mut next = vec![0; b.len() + 1];
    for (i, ac) in a.iter().enumerate() {
        next[0] = i + 1;
        for (j, bc) in b.iter().enumerate() {
            next[j + 1] = (old[j] + usize::from(ac != bc))
                .min(next[j] + 1)
                .min(old[j + 1] + 1);
            if i > 0 && j > 0 && *ac == b[j - 1] && a[i - 1] == *bc {
                next[j + 1] = next[j + 1].min(prior[j - 1] + 1);
            }
        }
        std::mem::swap(&mut prior, &mut old);
        std::mem::swap(&mut old, &mut next);
    }
    old[b.len()]
}
pub(super) fn spell(
    index: &SearchIndex,
    dictionaries: &Dictionaries,
    mut c: Cursor<'_>,
    v: RespVersion,
    out: &mut Vec<u8>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    let input = c.get()?;
    let collection_limit = execution.budget.collection_work();
    let work_limit = execution.budget.spelling_work();
    let (mut limit, mut full) = (1, false);
    let mut include = Vec::new();
    let mut exclude = BTreeSet::new();
    while c.more() {
        if c.eat(b"DISTANCE") {
            limit = c.number()?;
            if !(1..=4).contains(&limit) {
                return Err(invalid(
                    "bad distance given, distance must be a natural number between 1 to 4",
                ));
            }
        } else if c.eat(b"FULLSCOREINFO") {
            full = true;
        } else if c.eat(b"TERMS") {
            let yes = if c.eat(b"INCLUDE") {
                true
            } else if c.eat(b"EXCLUDE") {
                false
            } else {
                return Err(invalid("ERR expected INCLUDE or EXCLUDE"));
            };
            let name = c.get()?;
            let dict = dictionaries.get(name).ok_or_else(|| {
                invalid(format!(
                    "Dict does not exist: {}",
                    String::from_utf8_lossy(name)
                ))
            })?;
            if collection_limit.is_some_and(|limit| {
                dict.len()
                    .saturating_add(include.len())
                    .saturating_add(exclude.len())
                    > limit
            }) {
                return Err(invalid(
                    "ERR script spelling dictionary exceeds work budget",
                ));
            }
            if yes {
                include.extend(dict.iter().map(Vec::as_slice));
            } else {
                exclude.extend(dict.iter().map(Vec::as_slice));
            }
        } else if c.eat(b"DIALECT") {
            if !(1..=2).contains(&c.number()?) {
                return Err(invalid("ERR unsupported search dialect"));
            }
        } else {
            return Err(invalid("ERR unsupported SPELLCHECK option"));
        }
    }
    let vocabulary = if let Some(limit) = collection_limit {
        index.words_bounded(limit)?
    } else {
        index.words()
    };
    let mut output = Vec::new();
    let mut work = 0usize;
    for word in input
        .split(u8::is_ascii_whitespace)
        .filter(|w| !w.is_empty())
    {
        let word = word.to_ascii_lowercase();
        if execution
            .budget
            .reply_limits()
            .is_some_and(|limits| output.len() >= limits.nodes)
        {
            return Err(invalid("ERR command reply exceeds budget"));
        }
        if word.len() > 512 {
            return Err(invalid("ERR spelling term exceeds limit"));
        }
        if vocabulary.contains_key(word.as_slice()) || exclude.contains(word.as_slice()) {
            continue;
        }
        let chars = std::str::from_utf8(&word)
            .map_err(|_| invalid("ERR invalid term UTF-8"))?
            .chars()
            .collect::<Vec<_>>();
        let mut candidates = BTreeMap::new();
        for (&candidate, &count) in &vocabulary {
            if candidate.len() > 512 {
                continue;
            }
            work = work.saturating_add(chars.len().saturating_mul(candidate.len()));
            if work > work_limit {
                return Err(invalid("ERR spelling query exceeds work limit"));
            }
            let text = std::str::from_utf8(candidate)
                .map_err(|_| invalid("ERR invalid indexed term UTF-8"))?;
            if distance(&chars, &text.chars().collect::<Vec<_>>(), limit) <= limit {
                candidates.insert(candidate, count);
            }
        }
        for &candidate in &include {
            if candidate.len() > 512 {
                continue;
            }
            work = work.saturating_add(chars.len().saturating_mul(candidate.len()));
            if work > work_limit {
                return Err(invalid("ERR spelling query exceeds work limit"));
            }
            let text = std::str::from_utf8(candidate)
                .map_err(|_| invalid("ERR invalid dictionary UTF-8"))?;
            if distance(&chars, &text.chars().collect::<Vec<_>>(), limit) <= limit {
                candidates.entry(candidate).or_insert(0);
            }
        }
        let mut candidates = candidates.into_iter().collect::<Vec<_>>();
        candidates.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.cmp(a.0)));
        output.push((word, candidates));
    }
    #[cfg(feature = "lua")]
    if let Some(emit) = execution.sink.as_deref_mut() {
        let mut nodes = 8usize;
        let mut bound = 128usize;
        for (term, suggestions) in &output {
            nodes = nodes.saturating_add(4 + suggestions.len().saturating_mul(3));
            bound = bound.saturating_add(term.len() + 48);
            for (term, _) in suggestions {
                bound = bound.saturating_add(term.len() + 64);
            }
        }
        if execution
            .budget
            .reply_limits()
            .is_some_and(|limits| nodes > limits.nodes || bound > limits.frame_bytes)
        {
            return Err(invalid("ERR command reply exceeds budget"));
        }
        emit(
            out,
            crate::engine::ReadReply::Spell(&SpellPage {
                rows: &output,
                full,
                documents: index.documents(),
                bound,
            }),
        );
        return Ok(());
    }
    wire_spell(&output, full, index.documents(), v, out)
}

pub(crate) type SpellRows<'a> = [(Vec<u8>, Vec<(&'a [u8], usize)>)];

#[cfg(feature = "lua")]
pub struct SpellPage<'a> {
    pub(crate) rows: &'a SpellRows<'a>,
    pub(crate) full: bool,
    pub(crate) documents: usize,
    pub(crate) bound: usize,
}

pub(crate) fn wire_spell(
    output: &SpellRows<'_>,
    full: bool,
    documents: usize,
    v: RespVersion,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let modern = v == RespVersion::Resp3;
    if modern {
        header(out, b'%', if full { 2 } else { 1 });
        if full {
            out.extend_from_slice(b"+total_docs\r\n");
            int(out, documents as i64);
        }
        out.extend_from_slice(b"+results\r\n");
        header(out, b'%', output.len());
    } else {
        header(out, b'*', output.len() + usize::from(full));
        if full {
            int(out, documents as i64);
        }
    }
    for (term, suggestions) in output {
        if !modern {
            out.extend_from_slice(b"*3\r\n+TERM\r\n");
        }
        bulk(out, Some(term));
        header(out, b'*', suggestions.len());
        for (term, hits) in suggestions {
            let score = *hits as f64 / if full { 1. } else { documents.max(1) as f64 };
            let score = query::score(score);
            if modern {
                header(out, b'%', 1);
                bulk(out, Some(term));
                out.push(b',');
                out.extend_from_slice(score.as_bytes());
                out.extend_from_slice(b"\r\n");
            } else {
                header(out, b'*', 2);
                bulk(out, Some(score.as_bytes()));
                bulk(out, Some(term));
            }
        }
    }
    Ok(())
}
