//! Text offsets are reconstructed for returned fields only. Ordinary indexing
//! and queries retain no byte-offset array or duplicate query-term plan.
use super::selection::{ScorePart, ScoreTerm, ScoreTerms};
use super::{Document, FieldKind, Language, SearchIndex, SearchMatch, projection, text};
use crate::time::Instant;
use std::{collections::BTreeMap, io, ops::Range};

pub struct TextMatches {
    parts: ScoreTerms,
    deadline: Option<Instant>,
}
pub struct TextSpan {
    pub range: Range<usize>,
    pub position: usize,
    pub term: usize,
    pub weight: f64,
}
#[derive(Clone, Copy)]
pub struct SummaryOptions<'a> {
    pub context: usize,
    pub fragments: usize,
    pub separator: &'a [u8],
}
#[derive(Clone, Copy, Default)]
pub struct TextPresentation<'a> {
    pub highlight: Option<(&'a [u8], &'a [u8])>,
    pub summary: Option<SummaryOptions<'a>>,
}
impl TextPresentation<'_> {
    pub fn render(
        self,
        raw: &[u8],
        spans: &[TextSpan],
        limit: usize,
        deadline: Option<Instant>,
    ) -> io::Result<Option<Vec<u8>>> {
        super::check_deadline(deadline)?;
        fn append(out: &mut Vec<u8>, raw: &[u8], limit: usize) -> io::Result<()> {
            if out.len().saturating_add(raw.len()) > limit {
                return Err(super::invalid("ERR search reply exceeds service limit"));
            }
            out.extend_from_slice(raw);
            Ok(())
        }
        fn compact(raw: &[u8]) -> Vec<u8> {
            let mut result = Vec::with_capacity(raw.len());
            let mut space = false;
            for &byte in raw {
                if byte.is_ascii_whitespace() {
                    if !space {
                        result.push(b' ');
                    }
                    space = true;
                } else {
                    result.push(byte);
                    space = false;
                }
            }
            result
        }
        let Some(summary) = self.summary else {
            let Some((open, close)) = self.highlight else {
                return Ok(None);
            };
            if spans.is_empty() {
                return Ok(None);
            }
            let mut out = Vec::with_capacity(raw.len().min(limit));
            let mut cursor = 0;
            for (i, span) in spans.iter().enumerate() {
                if i.is_multiple_of(256) {
                    super::check_deadline(deadline)?;
                }
                if span.range.start < cursor {
                    continue;
                }
                append(&mut out, &raw[cursor..span.range.start], limit)?;
                append(&mut out, open, limit)?;
                append(&mut out, &raw[span.range.clone()], limit)?;
                append(&mut out, close, limit)?;
                cursor = span.range.end;
            }
            append(&mut out, &raw[cursor..], limit)?;
            return Ok(Some(out));
        };
        if spans.is_empty() {
            if self.highlight.is_some() {
                return Ok(None);
            }
            let length = summary
                .context
                .saturating_mul(summary.fragments)
                .saturating_mul(6)
                .saturating_add(6)
                .min(raw.len());
            let mut result = compact(&raw[..length]);
            while result.len() > 1 && !text::separator(*result.last().unwrap()) {
                result.pop();
            }
            while result.last().is_some_and(u8::is_ascii_whitespace) {
                result.pop();
            }
            if result.len() > limit {
                return Err(super::invalid("ERR search reply exceeds service limit"));
            }
            return Ok(Some(result));
        }
        struct Fragment {
            first: usize,
            end: usize,
            score: f64,
        }
        let mut fragments = Vec::<Fragment>::new();
        let mut seen = std::collections::BTreeSet::new();
        for (i, span) in spans.iter().enumerate() {
            if i.is_multiple_of(256) {
                super::check_deadline(deadline)?;
            }
            if i == 0 || span.position.saturating_sub(spans[i - 1].position) > 8 {
                fragments.push(Fragment {
                    first: i,
                    end: i + 1,
                    score: 0.,
                });
                seen.clear();
            }
            let fragment = fragments.last_mut().unwrap();
            fragment.end = i + 1;
            if seen.insert(span.term) {
                fragment.score += span.weight;
            }
        }
        let mut chosen: Vec<_> = (0..fragments.len()).collect();
        chosen.sort_by(|&a, &b| {
            fragments[b]
                .score
                .total_cmp(&fragments[a].score)
                .then(a.cmp(&b))
        });
        chosen.truncate(summary.fragments);
        chosen.sort_unstable();
        super::check_deadline(deadline)?;
        let mut out = Vec::new();
        for (at, &index) in chosen.iter().enumerate() {
            let fragment = &fragments[index];
            let first = &spans[fragment.first];
            let last = &spans[fragment.end - 1];
            let inner_words = last
                .position
                .saturating_sub(first.position)
                .saturating_add(1)
                .saturating_sub(fragment.end - fragment.first);
            let (mut start, mut end) = (first.range.start, last.range.end);
            if summary.context > inner_words {
                let context = ((summary.context - inner_words) / 2).saturating_mul(6);
                let before = at.checked_sub(1).map_or(0, |previous| {
                    spans[fragments[chosen[previous]].end - 1].range.end
                });
                let after = chosen
                    .get(at + 1)
                    .map_or(raw.len().saturating_sub(1), |&next| {
                        spans[fragments[next].first].range.start
                    });
                start = start.saturating_sub(context).max(before);
                while start < first.range.start && !text::separator(raw[start]) {
                    start += 1;
                }
                while start < first.range.start && text::separator(raw[start]) {
                    start += 1;
                }
                let mut limit_after = end.saturating_add(context).min(after);
                while limit_after > end && !text::separator(raw[limit_after]) {
                    limit_after -= 1;
                }
                while limit_after > end && text::separator(raw[limit_after]) {
                    limit_after -= 1;
                }
                end = limit_after.saturating_add(1).max(end).min(raw.len());
            }
            let mut rendered = Vec::new();
            let mut cursor = start;
            for (i, span) in spans[fragment.first..fragment.end].iter().enumerate() {
                if i.is_multiple_of(256) {
                    super::check_deadline(deadline)?;
                }
                if span.range.start < cursor {
                    continue;
                }
                append(&mut rendered, &raw[cursor..span.range.start], limit)?;
                if let Some((open, _)) = self.highlight {
                    append(&mut rendered, open, limit)?;
                }
                append(&mut rendered, &raw[span.range.clone()], limit)?;
                if let Some((_, close)) = self.highlight {
                    append(&mut rendered, close, limit)?;
                }
                cursor = span.range.end;
            }
            append(&mut rendered, &raw[cursor..end], limit)?;
            append(&mut out, &compact(&rendered), limit)?;
            append(&mut out, summary.separator, limit)?;
        }
        Ok(Some(out))
    }
}
impl TextMatches {
    pub(super) fn new(parts: ScoreTerms, deadline: Option<Instant>) -> Self {
        Self { parts, deadline }
    }
}
fn collect<'a>(
    parts: &'a [ScorePart],
    doc: &Document,
    no_fields: bool,
    terms: &mut BTreeMap<&'a [u8], &'a ScoreTerm>,
    first: bool,
) -> bool {
    let mut found = false;
    for part in parts {
        let matched = match part {
            ScorePart::Term(term)
                if !term.tag
                    && let Some(extras) = &doc.extras
                    && extras.frequencies.contains_key(&term.word)
                    && (no_fields
                        || term.fields.iter().any(|field| {
                            extras
                                .terms
                                .binary_search_by(|(i, word)| {
                                    i.cmp(field).then_with(|| word.cmp(&term.word))
                                })
                                .is_ok()
                        })) =>
            {
                terms.entry(&term.word).or_insert(term);
                true
            }
            ScorePart::Group { eligible, .. }
                if eligible
                    .as_ref()
                    .is_some_and(|ids| !ids.contains(&doc.order)) =>
            {
                false
            }
            ScorePart::Group { parts, first, .. } => collect(parts, doc, no_fields, terms, *first),
            ScorePart::Weighted { parts, .. } => collect(parts, doc, no_fields, terms, false),
            _ => false,
        };
        found |= matched;
        if first && matched {
            break;
        }
    }
    found
}
impl SearchIndex {
    pub fn text_spans(
        &self,
        query: &TextMatches,
        hit: &SearchMatch<'_>,
        field_name: &[u8],
        raw: &[u8],
        work_limit: usize,
    ) -> io::Result<Vec<TextSpan>> {
        super::check_deadline(query.deadline)?;
        let Some(field) = self
            .schema
            .fields
            .iter()
            .find(|field| field.name == field_name)
        else {
            return Ok(Vec::new());
        };
        if !matches!(field.kind, FieldKind::Text) || field.options.noindex {
            return Ok(Vec::new());
        }
        let Some(doc) = self.data.docs.get(hit.identity) else {
            return Ok(Vec::new());
        };
        let mut terms = BTreeMap::new();
        collect(
            &query.parts,
            doc,
            self.schema.options.no_fields,
            &mut terms,
            false,
        );
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let Some(projection) = doc.raw().map(AsRef::as_ref) else {
            return Ok(Vec::new());
        };
        let indexing = projection::indexing_options(projection)?;
        let language = projection::columns(projection)?
            .iter()
            .find(|column| column.index == projection::METADATA)
            .map(|column| projection::metadata(column.value))
            .transpose()?
            .and_then(|metadata| metadata.language)
            .map(text::stemmer)
            .transpose()?
            .unwrap_or(self.stemmer);
        let terms: Vec<_> = terms.into_iter().collect();
        let find = |word: &[u8]| terms.iter().position(|(target, _)| *target == word);
        let mut spans = Vec::new();
        let mut position = 0;
        for (visited, (raw_word, mut range)) in text::spans(language, raw).enumerate() {
            if visited.is_multiple_of(256) {
                super::check_deadline(query.deadline)?;
            }
            let word = text::lowercase(&raw_word);
            if language != Language::Chinese && self.stopwords.contains(&word) {
                continue;
            }
            let matching = find(&word)
                .or_else(|| {
                    (!field.options.nostem && word.len() >= indexing.min_stem as usize)
                        .then(|| text::stem(&language, &word).and_then(|stem| find(&stem)))
                        .flatten()
                })
                .or_else(|| {
                    (field.options.phonetic && word.len() >= indexing.min_phonetic as usize)
                        .then(|| text::phonetic(&word).and_then(|term| find(&term)))
                        .flatten()
                })
                .or_else(|| {
                    self.synonym_groups.get(&word).and_then(|groups| {
                        groups.iter().find_map(|&group| {
                            let term = [b"~".as_slice(), &self.schema.synonyms[group].0].concat();
                            find(&term)
                        })
                    })
                });
            if let Some(term) = matching {
                if language != Language::Chinese {
                    range.end = range.start
                        + raw[range.start..]
                            .iter()
                            .position(|byte| *byte == 0 || text::separator(*byte))
                            .unwrap_or(raw.len() - range.start);
                }
                if !range.is_empty() {
                    if spans.len() >= work_limit / size_of::<TextSpan>() {
                        return Err(super::invalid(
                            "ERR search text offsets exceed service limit",
                        ));
                    }
                    spans.push(TextSpan {
                        range,
                        position,
                        term,
                        weight: terms[term].1.idf,
                    });
                }
            }
            position += 1;
        }
        super::check_deadline(query.deadline)?;
        Ok(spans)
    }
}
