use super::TermKind;

pub(super) fn length(raw: &[u8]) -> usize {
    std::str::from_utf8(raw).map_or(raw.len(), |s| s.chars().count())
}
fn units(raw: &[u8]) -> Vec<u32> {
    std::str::from_utf8(raw).map_or_else(
        |_| raw.iter().map(|&b| u32::from(b)).collect(),
        |s| s.chars().map(u32::from).collect(),
    )
}
pub(super) fn matches(kind: TermKind, needle: &[u8], word: &[u8]) -> bool {
    match kind {
        TermKind::Word => needle == word,
        TermKind::Never => false,
        TermKind::Affix {
            leading: false,
            trailing: true,
        } => word.starts_with(needle),
        TermKind::Affix {
            leading: true,
            trailing: false,
        } => word.ends_with(needle),
        TermKind::Affix {
            leading: true,
            trailing: true,
        } => needle.is_empty() || word.windows(needle.len()).any(|part| part == needle),
        TermKind::Affix {
            leading: false,
            trailing: false,
        } => needle == word,
        TermKind::Fuzzy(distance) => fuzzy(needle, word, distance as usize),
        TermKind::Glob => glob(needle, word),
    }
}
fn fuzzy(query: &[u8], word: &[u8], limit: usize) -> bool {
    let query = units(query);
    // Fuzzy dictionary traversal folds stored runes as well as the query.
    // Ordinary TEXT words are already lowercased, while phonetic codes and
    // synonym identifiers can retain capitals in the same dictionary.
    let word: Vec<u32> = std::str::from_utf8(word).map_or_else(
        |_| {
            word.iter()
                .map(|byte| u32::from(byte.to_ascii_lowercase()))
                .collect()
        },
        |word| {
            word.chars()
                .flat_map(char::to_lowercase)
                .map(u32::from)
                .collect()
        },
    );
    within::<false, _>(&query, &word, limit)
}

/// Spelling accepts adjacent transpositions. Fuzzy terms use ordinary
/// Levenshtein distance after folding the candidate.
pub fn spelling_matches(query: &[char], text: &str, limit: usize) -> bool {
    let word: smallvec::SmallVec<[char; 32]> = text.chars().collect();
    within::<true, _>(query, &word, limit)
}

fn within<const TRANSPOSE: bool, T: Eq>(query: &[T], word: &[T], limit: usize) -> bool {
    if limit >= query.len().max(word.len()) {
        return true;
    }
    if query.len().abs_diff(word.len()) > limit {
        return false;
    }
    let mut previous: Vec<_> = (0..=word.len()).map(|n| n.min(limit + 1)).collect();
    let mut current = vec![limit + 1; word.len() + 1];
    let mut prior = if TRANSPOSE {
        current.clone()
    } else {
        Vec::new()
    };
    for (i, letter) in query.iter().enumerate() {
        let row = i + 1;
        let start = row.saturating_sub(limit).max(1);
        let end = row.saturating_add(limit).min(word.len());
        current[0] = row.min(limit + 1);
        if start > 1 {
            current[start - 1] = limit + 1;
        }
        let mut best = current[0];
        for at in start..=end {
            current[at] = (previous[at] + 1)
                .min(current[at - 1] + 1)
                .min(previous[at - 1] + usize::from(letter != &word[at - 1]));
            if TRANSPOSE
                && i > 0
                && at > 1
                && letter == &word[at - 2]
                && query[i - 1] == word[at - 1]
            {
                current[at] = current[at].min(prior[at - 2] + 1);
            }
            best = best.min(current[at]);
        }
        if end < word.len() {
            current[end + 1] = limit + 1;
        }
        if best > limit {
            return false;
        }
        if TRANSPOSE {
            std::mem::swap(&mut prior, &mut previous);
        }
        std::mem::swap(&mut current, &mut previous);
    }
    previous[word.len()] <= limit
}
#[derive(Clone, Copy)]
enum Part {
    Star,
    Any,
    Literal(u32),
}
fn glob(pattern: &[u8], word: &[u8]) -> bool {
    let mut escaped = false;
    let pattern: Vec<_> = units(pattern)
        .into_iter()
        .filter_map(|c| {
            if c == u32::from(b'\\') && !escaped {
                escaped = true;
                return None;
            }
            let part = if !escaped && c == u32::from(b'*') {
                Part::Star
            } else if !escaped && c == u32::from(b'?') {
                Part::Any
            } else {
                Part::Literal(c)
            };
            escaped = false;
            Some(part)
        })
        .collect();
    let word = units(word);
    let (mut at, mut pos, mut star) = (0, 0, None);
    while pos < word.len() {
        match pattern.get(at) {
            Some(Part::Any) => {
                at += 1;
                pos += 1;
            }
            Some(Part::Literal(c)) if *c == word[pos] => {
                at += 1;
                pos += 1;
            }
            Some(Part::Star) => {
                at += 1;
                star = Some((at, pos));
            }
            _ => {
                let Some((after, consumed)) = star.as_mut() else {
                    return false;
                };
                *consumed += 1;
                pos = *consumed;
                at = *after;
            }
        }
    }
    while matches!(pattern.get(at), Some(Part::Star)) {
        at += 1;
    }
    at == pattern.len()
}
