//! Positional checks touch only posting candidates. They reuse committed field
//! projections and add no permanent per-token allocation to ordinary indexes.
use super::{SearchIndex, Term, TermKind, allows, pattern, text};
use crate::native::search::{Document, DocumentKind, FieldKind, projection};
use serde_json::Value;
use std::{borrow::Cow, io};

fn work(used: &mut usize, amount: usize) -> io::Result<()> {
    *used = used.saturating_add(amount);
    if *used > 16 * 1024 * 1024 {
        return Err(super::invalid(
            "SEARCH_QUERY_BAD Positional query work limit exceeded",
        ));
    }
    Ok(())
}
struct Target {
    word: Vec<u8>,
    stem: Option<Vec<u8>>,
    kind: TermKind,
}
struct Token {
    word: Vec<u8>,
    stem: Option<Vec<u8>>,
    position: usize,
}
pub(super) fn matches(
    index: &SearchIndex,
    doc: &Document,
    terms: &[Term<'_>],
    scope: Option<&[usize]>,
    exact: bool,
    slop: usize,
    options: super::QueryOptions,
    used: &mut usize,
) -> io::Result<bool> {
    let targets: Vec<_> = terms
        .iter()
        .map(|term| {
            let word = text::lowercase(&if term.kind == TermKind::Glob {
                Cow::Borrowed(term.raw)
            } else {
                text::unescape(term.raw)
            });
            let stem = (!exact
                && !options.verbatim
                && index
                    .schema
                    .fields
                    .iter()
                    .enumerate()
                    .any(|(i, field)| allows(scope, i) && !field.options.nostem)
                && term.kind == TermKind::Word)
                .then(|| text::stem(&index.stemmer, &word))
                .flatten();
            Target {
                word,
                stem,
                kind: term.kind,
            }
        })
        .collect();
    let indexing = projection::indexing_options(&doc.raw)?;
    let mut tokens = Vec::new();
    let mut position = 0usize;
    for column in projection::columns(&doc.raw)? {
        // The decoder retained only deadlines at or after this minimum. Older
        // columns remain in the durable projection but contributed no postings.
        if column
            .expires
            .is_some_and(|deadline| doc.field_deadline.is_none_or(|live| deadline < live))
        {
            continue;
        }
        let field_id = column.index;
        let Some(field) = index.schema.fields.get(field_id) else {
            continue;
        };
        if field.options.noindex || !matches!(field.kind, FieldKind::Text) {
            continue;
        }
        let values: Vec<Cow<'_, [u8]>> = if index.schema.source == DocumentKind::Hash {
            vec![Cow::Borrowed(column.value)]
        } else {
            let mut result = Vec::new();
            for value in
                serde_json::from_slice::<Vec<Value>>(column.value).map_err(io::Error::other)?
            {
                match value {
                    Value::String(value) => result.push(Cow::Owned(value.into_bytes())),
                    Value::Number(value) => result.push(Cow::Owned(value.to_string().into_bytes())),
                    Value::Array(values) => {
                        for value in values {
                            if let Value::String(value) = value {
                                result.push(Cow::Owned(value.into_bytes()));
                            }
                        }
                    }
                    _ => {}
                }
            }
            result
        };
        for (value_index, value) in values.into_iter().enumerate() {
            if value_index != 0 {
                position = position.saturating_add(100);
            }
            for raw in text::tokens(&value) {
                work(used, raw.len().saturating_add(1))?;
                let word = text::lowercase(&raw);
                if index.stopwords.contains(&word) {
                    continue;
                }
                let stem =
                    (!exact && !field.options.nostem && word.len() >= indexing.min_stem as usize)
                        .then(|| text::stem(&index.stemmer, &word))
                        .flatten();
                tokens.push(Token {
                    word,
                    stem,
                    position,
                });
                position = position.saturating_add(1);
            }
        }
    }
    let accepts = |target: &Target, token: &Token| {
        if target.kind != TermKind::Word {
            return pattern::matches(target.kind, &target.word, &token.word);
        }
        target.word == token.word
            || !exact
                && target.stem.as_ref().is_some_and(|stem| {
                    token.word == stem[1..] || token.stem.as_ref() == Some(stem)
                })
    };
    if exact || options.in_order {
        for start in 0..tokens.len().saturating_add(1).saturating_sub(targets.len()) {
            let mut next = start;
            let mut all = true;
            let limit = tokens[start]
                .position
                .saturating_add(targets.len().saturating_sub(1))
                .saturating_add(if exact { 0 } else { slop });
            for target in &targets {
                loop {
                    work(used, 1)?;
                    if next == tokens.len() || tokens[next].position > limit {
                        all = false;
                        break;
                    }
                    let found = accepts(target, &tokens[next]);
                    next += 1;
                    if found {
                        break;
                    }
                }
                if !all {
                    break;
                }
            }
            if all {
                return Ok(true);
            }
        }
    } else {
        for start in 0..tokens.len() {
            let limit = tokens[start]
                .position
                .saturating_add(targets.len().saturating_sub(1))
                .saturating_add(slop);
            let end = tokens.partition_point(|token| token.position <= limit);
            if end - start < targets.len() {
                continue;
            }
            let window = &tokens[start..end];
            let mut assignments: Vec<Option<usize>> = vec![None; window.len()];
            let mut matched = true;
            for target in 0..targets.len() {
                let mut queue = vec![target];
                let mut parent: Vec<Option<(usize, usize)>> = vec![None; targets.len()];
                let mut seen = vec![false; window.len()];
                let mut cursor = 0;
                let mut path = None;
                while cursor < queue.len() && path.is_none() {
                    let current = queue[cursor];
                    cursor += 1;
                    for (position, token) in window.iter().enumerate() {
                        work(used, 1)?;
                        if seen[position] || !accepts(&targets[current], token) {
                            continue;
                        }
                        seen[position] = true;
                        if let Some(previous) = assignments[position] {
                            if previous != target && parent[previous].is_none() {
                                parent[previous] = Some((current, position));
                                queue.push(previous);
                            }
                        } else {
                            path = Some((current, position));
                            break;
                        }
                    }
                }
                let Some((mut current, mut position)) = path else {
                    matched = false;
                    break;
                };
                loop {
                    assignments[position] = Some(current);
                    let Some((previous, previous_position)) = parent[current] else {
                        break;
                    };
                    current = previous;
                    position = previous_position;
                }
            }
            if matched {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
