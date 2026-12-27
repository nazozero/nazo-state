use super::TermKind;
use std::borrow::Cow;

pub(super) fn length(raw: &[u8]) -> usize {
    std::str::from_utf8(raw).map_or(raw.len(), |s| s.chars().count())
}

pub(super) enum Pattern<'a> {
    Word(Cow<'a, [u8]>),
    Prefix(Cow<'a, [u8]>),
    Suffix(Cow<'a, [u8]>),
    Contains(Cow<'a, [u8]>),
    Fuzzy(Vec<char>, usize),
    Glob(Vec<Part>),
    Never,
}

impl<'a> Pattern<'a> {
    pub(super) fn new(kind: TermKind, needle: Cow<'a, [u8]>) -> Self {
        match kind {
            TermKind::Word
            | TermKind::Affix {
                leading: false,
                trailing: false,
            } => Self::Word(needle),
            TermKind::Affix {
                leading: false,
                trailing: true,
            } => Self::Prefix(needle),
            TermKind::Affix {
                leading: true,
                trailing: false,
            } => Self::Suffix(needle),
            TermKind::Affix {
                leading: true,
                trailing: true,
            } => Self::Contains(needle),
            TermKind::Never => Self::Never,
            TermKind::Fuzzy(distance) => {
                let query = match std::str::from_utf8(&needle) {
                    Ok(s) => s.chars().collect(),
                    Err(_) => needle.iter().copied().map(char::from).collect(),
                };
                Self::Fuzzy(query, distance.into())
            }
            TermKind::Glob => Self::Glob(match std::str::from_utf8(&needle) {
                Ok(s) => parts(s.chars()),
                Err(_) => parts(needle.iter().copied().map(char::from)),
            }),
        }
    }

    pub(super) fn matches(&self, word: &[u8]) -> bool {
        match self {
            Self::Word(s) => s.as_ref() == word,
            Self::Prefix(s) => word.starts_with(s),
            Self::Suffix(s) => word.ends_with(s),
            Self::Contains(s) => {
                s.is_empty() || word.windows(s.len()).any(|part| part == s.as_ref())
            }
            Self::Never => false,
            // Dictionary entries can retain uppercase phonetic codes or synonyms.
            Self::Fuzzy(query, limit) => {
                if !word.is_ascii()
                    && let Ok(s) = std::str::from_utf8(word)
                {
                    within::<false>(query, s.chars().flat_map(char::to_lowercase), *limit)
                } else {
                    word.len().abs_diff(query.len()) <= *limit
                        && within::<false>(
                            query,
                            word.iter().map(|b| char::from(b.to_ascii_lowercase())),
                            *limit,
                        )
                }
            }
            Self::Glob(parts) => match std::str::from_utf8(word) {
                Ok(s) => glob(parts, s.chars()),
                Err(_) => glob(parts, word.iter().copied().map(char::from)),
            },
        }
    }
}

/// SPELLCHECK includes adjacent transpositions.
///
/// # Panics
/// Panics if the caller exceeds the SPELLCHECK limit of four edits.
pub fn spelling_matches(query: &[char], text: &str, limit: usize) -> bool {
    text.chars().count().abs_diff(query.len()) <= limit
        && within::<true>(query, text.chars(), limit)
}

// Fuzzy queries allow three edits and SPELLCHECK four. Store only the
// diagonals within the limit, with one sentinel column on either side.
fn within<const TRANSPOSE: bool>(
    query: &[char],
    word: impl Iterator<Item = char>,
    limit: usize,
) -> bool {
    const MAX: usize = 4;
    assert!(limit <= MAX);
    let center = limit + 1;
    // Rotate references, not the contents of the three rows.
    let mut rows = [[center; 2 * MAX + 3]; 3];
    let [mut prior, mut previous, mut current] = rows.each_mut();
    for offset in 0..=limit {
        previous[center + offset] = offset;
    }
    let mut last = None;
    let mut row = 0;
    for letter in word {
        row += 1;
        if row > query.len() + limit {
            return false;
        }
        let start = row.saturating_sub(limit).max(1);
        let end = (row + limit).min(query.len());
        let mut best = row.min(center);
        current[center + start - row - 1] = best;
        for col in start..=end {
            // The same diagonal in the previous row ends one character earlier.
            let at = center + col - row;
            let mut cost = (previous[at + 1] + 1)
                .min(current[at - 1] + 1)
                .min(previous[at] + usize::from(letter != query[col - 1]));
            if TRANSPOSE && col > 1 && letter == query[col - 2] && last == Some(query[col - 1]) {
                cost = cost.min(prior[at] + 1);
            }
            current[at] = cost;
            best = best.min(cost);
        }
        if best > limit {
            return false;
        }
        if TRANSPOSE {
            last = Some(letter);
            std::mem::swap(&mut prior, &mut previous);
        }
        std::mem::swap(&mut current, &mut previous);
    }
    query.len().abs_diff(row) <= limit && previous[center + query.len() - row] <= limit
}

pub(super) enum Part {
    Star,
    Any,
    Literal(char),
}

fn parts(mut chars: impl Iterator<Item = char>) -> Vec<Part> {
    let mut parts = Vec::with_capacity(chars.size_hint().0);
    while let Some(c) = chars.next() {
        parts.push(match c {
            '*' => Part::Star,
            '?' => Part::Any,
            '\\' => match chars.next() {
                Some(literal) => Part::Literal(literal),
                None => break,
            },
            _ => Part::Literal(c),
        });
    }
    parts
}

fn glob(pattern: &[Part], mut word: impl Iterator<Item = char> + Clone) -> bool {
    let mut at = 0;
    let mut star = None;
    while let Some(c) = word.clone().next() {
        match pattern.get(at) {
            Some(Part::Star) => {
                at += 1;
                if at == pattern.len() {
                    return true;
                }
                star = Some((at, word.clone()));
                continue;
            }
            Some(Part::Any) => at += 1,
            Some(Part::Literal(literal)) if *literal == c => at += 1,
            _ => {
                let Some((after, retry)) = &mut star else {
                    return false;
                };
                retry.next();
                word = retry.clone();
                at = *after;
                continue;
            }
        }
        word.next();
    }
    pattern[at..].iter().all(|part| matches!(part, Part::Star))
}
