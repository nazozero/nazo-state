//! Positional checks touch only posting candidates. They reuse committed field
//! projections and add no permanent per-token allocation to ordinary indexes.
use super::{Evaluation, Term, TermKind, expandable, pattern, text};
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
pub(super) struct Target {
    pattern: pattern::Pattern<'static>,
    stem: Option<Vec<u8>>,
    phonetic: Option<Vec<u8>>,
}
struct Token {
    word: Vec<u8>,
    stem: Option<Vec<u8>>,
    phonetic: Option<Vec<u8>>,
    position: usize,
}
pub(super) fn targets(
    evaluation: &Evaluation<'_>,
    terms: &[Term<'_>],
    scope: Option<&[usize]>,
    exact: bool,
) -> Vec<Target> {
    let options = evaluation.options;
    let expand = !exact && !options.verbatim;
    let stems = expand && options.expander.stems() && expandable(evaluation.index, scope);
    let phonetics = expand && options.expander.phonetics(options.phonetic != Some(false));
    terms
        .iter()
        .map(|term| {
            let word = if term.kind == TermKind::Glob {
                text::lowercase(term.raw)
            } else {
                term.normalized(false)
            };
            let plain = term.kind == TermKind::Word && !term.verbatim();
            Target {
                stem: (plain && stems)
                    .then(|| {
                        text::stem(&options.language.unwrap_or(evaluation.index.stemmer), &word)
                    })
                    .flatten(),
                phonetic: (plain && phonetics)
                    .then(|| text::phonetic(&word))
                    .flatten(),
                pattern: pattern::Pattern::new(term.kind, Cow::Owned(word)),
            }
        })
        .collect()
}

pub(super) fn matches(
    evaluation: &mut Evaluation<'_>,
    doc: &Document,
    targets: &[Target],
    scope: Option<&[usize]>,
    exact: bool,
    slop: usize,
) -> io::Result<bool> {
    let options = evaluation.options;
    options.check_deadline()?;
    let used = &mut evaluation.positional_work;
    let mut tokens = Vec::new();
    positions::visit(
        evaluation.index,
        doc,
        !exact,
        scope,
        |word, stem, phonetic, position| {
            options.check_deadline()?;
            work(used, word.len().saturating_add(1))?;
            tokens.push(Token {
                word,
                stem,
                phonetic,
                position,
            });
            Ok(())
        },
    )?;
    let accepts = |target: &Target, token: &Token| {
        target.pattern.matches(&token.word)
            || target.phonetic.is_some() && target.phonetic == token.phonetic
            || target.stem.as_ref().is_some_and(|stem| {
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
            for target in targets {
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
