//! Positional checks touch only posting candidates. They reuse committed field
//! projections and add no permanent per-token allocation to ordinary indexes.
use super::{SearchIndex, Term, TermKind, allows, pattern, text};
use crate::native::search::{Document, positions};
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
    phonetic: Option<Vec<u8>>,
    kind: TermKind,
}
struct Token {
    word: Vec<u8>,
    stem: Option<Vec<u8>>,
    phonetic: Option<Vec<u8>>,
    position: usize,
}
#[allow(clippy::too_many_arguments)]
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
            let word = if term.kind == TermKind::Glob {
                text::lowercase(&Cow::Borrowed(term.raw))
            } else {
                term.normalized(false)
            };
            let stem = (!exact
                && !term.verbatim()
                && !options.verbatim
                && options.expander.stems()
                && (scope.is_none()
                    || index
                        .schema
                        .fields
                        .iter()
                        .enumerate()
                        .any(|(i, field)| allows(scope, i) && !field.options.nostem))
                && term.kind == TermKind::Word)
                .then(|| text::stem(&options.language.unwrap_or(index.stemmer), &word))
                .flatten();
            Target {
                phonetic: (!exact
                    && !term.verbatim()
                    && !options.verbatim
                    && options.expander.phonetics(options.phonetic != Some(false))
                    && term.kind == TermKind::Word)
                    .then(|| text::phonetic(&word))
                    .flatten(),
                word,
                stem,
                kind: term.kind,
            }
        })
        .collect();
    let mut tokens = Vec::new();
    positions::visit(index, doc, !exact, |word, stem, phonetic, position| {
        options.check_deadline()?;
        work(used, word.len().saturating_add(1))?;
        tokens.push(Token {
            word,
            stem,
            phonetic,
            position,
        });
        Ok(())
    })?;
    let accepts = |target: &Target, token: &Token| {
        if target.kind != TermKind::Word {
            return pattern::matches(target.kind, &target.word, &token.word);
        }
        target.word == token.word
            || !exact && target.phonetic.is_some() && target.phonetic == token.phonetic
            || !exact
                && target.stem.as_ref().is_some_and(|stem| {
                    token.word == stem[1..]
                        || token.stem.as_ref() == Some(stem)
                        || scope.is_none() && token.word == *stem
                })
    };
    if exact || options.in_order {
        for start in 0..tokens.len().saturating_add(1).saturating_sub(targets.len()) {
            options.check_deadline()?;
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
            options.check_deadline()?;
            let limit = tokens[start]
                .position
                .saturating_add(targets.len().saturating_sub(1))
                .saturating_add(slop);
            let end = tokens.partition_point(|token| token.position <= limit);
            if end - start < targets.len() {
                continue;
            }
            let window = &tokens[start..end];
            // assignments maps each token to its current target. The queue explores
            // displaced targets until a free token lets us reassign the path.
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
