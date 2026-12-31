//! Scorers share the evaluated query tree and committed token frequencies.
//! Explanations are constructed only when requested by the caller.
use super::{
    Document, SearchIndex, positions,
    selection::{ScorePart, ScoreTerm, ScoreTerms},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Scorer {
    #[default]
    Bm25Std,
    Bm25,
    TfIdf,
    TfIdfDocNorm,
    DisMax,
    DocScore,
}
impl Scorer {
    pub fn parse(name: &[u8]) -> Option<Self> {
        Self::resolve(name).map(|(_, scorer)| scorer)
    }

    /// Retain the canonical name for callers that also apply score normalization.
    pub fn resolve(name: &[u8]) -> Option<(&'static [u8], Self)> {
        const SCORERS: &[(&[u8], Scorer)] = &[
            (b"BM25STD", Scorer::Bm25Std),
            (b"BM25STD.NORM", Scorer::Bm25Std),
            (b"BM25STD.TANH", Scorer::Bm25Std),
            (b"BM25", Scorer::Bm25),
            (b"TFIDF", Scorer::TfIdf),
            (b"TFIDF.DOCNORM", Scorer::TfIdfDocNorm),
            (b"DISMAX", Scorer::DisMax),
            (b"DOCSCORE", Scorer::DocScore),
            (b"HAMMING", Scorer::DocScore),
        ];
        SCORERS
            .iter()
            .copied()
            .find(|(key, _)| name.eq_ignore_ascii_case(key))
    }
}
pub struct ScoreExplanation {
    pub description: String,
    pub children: Vec<ScoreExplanation>,
}
struct Part {
    score: f64,
    explanation: Option<ScoreExplanation>,
}
struct Evaluation<'a> {
    index: &'a SearchIndex,
    doc: &'a Document,
    scorer: Scorer,
    average: f64,
    penalty: f64,
    explain: bool,
}
impl Evaluation<'_> {
    fn term_frequency(&self, term: &ScoreTerm) -> Option<f64> {
        let extras = self.doc.extras.as_ref()?;
        let indexed = (self.index.schema.options.no_fields && !term.tag)
            || term.fields.iter().any(|&field| {
                extras
                    .terms
                    .binary_search_by(|(i, word)| i.cmp(&field).then_with(|| word.cmp(&term.word)))
                    .is_ok()
            });
        if !indexed {
            return None;
        }
        if term.tag {
            return Some(1.);
        }
        extras
            .frequencies
            .get(&term.word)
            .copied()
            .filter(|&n| n != 0)
            .map(|n| {
                if self.index.schema.options.no_frequencies {
                    1.
                } else {
                    n as f64
                }
            })
    }
    fn present(&self, part: &ScorePart) -> bool {
        match part {
            ScorePart::Virtual | ScorePart::Predicate { .. } | ScorePart::Geometry { .. } => true,
            ScorePart::Term(term) => self.term_frequency(term).is_some(),
            ScorePart::Group {
                parts, eligible, ..
            } => {
                eligible
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&self.doc.order))
                    && parts.iter().any(|part| self.present(part))
            }
            ScorePart::Weighted { parts, .. } => parts.iter().any(|part| self.present(part)),
        }
    }

    fn slop(&self, mut parts: &[ScorePart]) -> io::Result<usize> {
        // One aggregate child is the root iterator itself. Weight wrappers do
        // not add another positional level to that iterator.
        while let [
            ScorePart::Group {
                parts: children,
                first: false,
                ..
            },
        ]
        | [
            ScorePart::Weighted {
                parts: children, ..
            },
        ] = parts
        {
            parts = children;
        }
        let children: Vec<_> = parts.iter().filter(|part| self.present(part)).collect();
        if children.len() <= 1 {
            return Ok(1);
        }
        if self.index.schema.options.no_offsets {
            return Ok(children.len() - 1);
        }
        fn terms<'a>(part: &'a ScorePart, words: &mut BTreeSet<&'a [u8]>) {
            match part {
                ScorePart::Term(term) => {
                    words.insert(&term.word);
                }
                ScorePart::Group { parts, .. } | ScorePart::Weighted { parts, .. } => {
                    for part in parts {
                        terms(part, words);
                    }
                }
                ScorePart::Virtual | ScorePart::Predicate { .. } | ScorePart::Geometry { .. } => {}
            }
        }
        let mut wanted = BTreeSet::new();
        for part in &children {
            terms(part, &mut wanted);
        }
        let mut offsets = BTreeMap::<Vec<u8>, Vec<usize>>::new();
        positions::visit(
            self.index,
            self.doc,
            true,
            None,
            |word, stem, phonetic, position| {
                if wanted.contains(word.as_slice()) {
                    offsets.entry(word).or_default().push(position);
                }
                if let Some(stem) = stem
                    && wanted.contains(stem.as_slice())
                {
                    offsets.entry(stem).or_default().push(position);
                }
                if let Some(phonetic) = phonetic
                    && wanted.contains(phonetic.as_slice())
                {
                    offsets.entry(phonetic).or_default().push(position);
                }
                Ok(())
            },
        )?;
        fn collect(
            evaluation: &Evaluation<'_>,
            part: &ScorePart,
            offsets: &BTreeMap<Vec<u8>, Vec<usize>>,
            out: &mut Vec<usize>,
        ) {
            if !evaluation.present(part) {
                return;
            }
            match part {
                ScorePart::Term(term) => {
                    if let Some(positions) = offsets.get(&term.word) {
                        out.extend_from_slice(positions);
                    }
                }
                ScorePart::Group { parts, first, .. } => {
                    for part in parts {
                        if evaluation.present(part) {
                            collect(evaluation, part, offsets, out);
                            if *first {
                                break;
                            }
                        }
                    }
                }
                ScorePart::Weighted { parts, .. } => {
                    for part in parts {
                        collect(evaluation, part, offsets, out);
                    }
                }
                ScorePart::Virtual | ScorePart::Predicate { .. } | ScorePart::Geometry { .. } => {}
            }
        }
        let mut last = Vec::<usize>::new();
        let mut squared = 0u64;
        for child in &children {
            let mut positions = Vec::new();
            collect(self, child, &offsets, &mut positions);
            if positions.is_empty() {
                continue;
            }
            positions.sort_unstable();
            positions.dedup();
            if !last.is_empty() {
                let (mut i, mut j) = (0, 0);
                let mut distance = usize::MAX;
                while i < last.len() && j < positions.len() {
                    distance = distance.min(last[i].abs_diff(positions[j]));
                    if distance <= 1 {
                        break;
                    }
                    if last[i] < positions[j] {
                        i += 1;
                    } else {
                        j += 1;
                    }
                }
                squared = squared.saturating_add((distance as u64).saturating_mul(distance as u64));
            }
            last = positions;
        }
        Ok(if squared == 0 {
            children.len() - 1
        } else {
            (squared as f64).sqrt() as usize
        }
        .max(1))
    }
    fn aggregate(
        &self,
        parts: &[ScorePart],
        first: bool,
        union: bool,
        factor: f64,
    ) -> Option<Part> {
        let mut result = None::<f64>;
        let mut explanations = Vec::new();
        for part in parts {
            if let Some(part) = self.part(part) {
                result = Some(match result {
                    None => part.score,
                    Some(score) if self.scorer == Scorer::DisMax && union => score.max(part.score),
                    Some(score) => score + part.score,
                });
                if let Some(explanation) = part.explanation {
                    explanations.push(explanation);
                }
                if first {
                    break;
                }
            }
        }
        let children_score = result?;
        let score = children_score * factor;
        let explanation = self.explain.then(|| {
            if explanations.len() == 1
                && factor == 1.
                && parts
                    .iter()
                    .filter(|part| part.estimated_documents(self.index) != 0)
                    .take(2)
                    .count()
                    == 1
            {
                return explanations.pop().unwrap();
            }
            let description = match self.scorer {
                Scorer::Bm25Std | Scorer::Bm25 => {
                    format!("(Weight {factor:.2} * children BM25 {children_score:.2})")
                }
                Scorer::DisMax => {
                    format!("{score:.2} = Weight {factor:.2} * children DISMAX {children_score:.2}")
                }
                _ => format!("(Weight {factor:.2} * total children TFIDF {children_score:.2})"),
            };
            ScoreExplanation {
                description,
                children: explanations,
            }
        });
        Some(Part { score, explanation })
    }
    fn part(&self, part: &ScorePart) -> Option<Part> {
        self.weighted(part, 1.)
    }
    fn zero_frequency(&self, weight: f64) -> Part {
        Part {
            score: 0.,
            explanation: self.explain.then(|| ScoreExplanation {
                description: match self.scorer {
                    Scorer::Bm25Std => "Irrelevant token -> score is 0".into(),
                    Scorer::Bm25 => "Frequency 0 -> value 0".into(),
                    Scorer::DisMax => format!("DISMAX 0.00 = Weight {weight:.2} * Frequency 0"),
                    _ => format!("(TFIDF 0.00 = Weight {weight:.2} * Frequency 0)"),
                },
                children: Vec::new(),
            }),
        }
    }
    fn weighted(&self, part: &ScorePart, factor: f64) -> Option<Part> {
        if matches!(part, ScorePart::Geometry { .. }) {
            return Some(self.zero_frequency(0.));
        }
        if matches!(part, ScorePart::Predicate { .. }) && self.scorer == Scorer::Bm25Std {
            return Some(Part {
                score: 0.,
                explanation: self.explain.then(|| ScoreExplanation {
                    description: "Irrelevant token -> score is 0".into(),
                    children: Vec::new(),
                }),
            });
        }
        let virtual_token = matches!(part, ScorePart::Virtual | ScorePart::Predicate { .. });
        let (frequency, bm25_idf, idf, word) = match part {
            ScorePart::Group {
                parts,
                first,
                eligible,
                union,
            } => {
                if eligible
                    .as_ref()
                    .is_some_and(|ids| !ids.contains(&self.doc.order))
                {
                    return None;
                }
                return self.aggregate(parts, *first, *union, factor);
            }
            ScorePart::Weighted {
                factor: weight,
                parts,
            } => {
                return match parts.as_slice() {
                    [part] => self.weighted(part, factor * weight),
                    _ => self.aggregate(parts, false, false, factor * weight),
                };
            }
            ScorePart::Virtual | ScorePart::Predicate { .. } => (1., 1., 1., b"*".as_slice()),
            ScorePart::Geometry { .. } => unreachable!("geometry score returned above"),
            ScorePart::Term(term) => {
                let frequency = self.term_frequency(term)?;
                let idf = if matches!(
                    self.scorer,
                    Scorer::Bm25 | Scorer::TfIdf | Scorer::TfIdfDocNorm
                ) {
                    let count = term.documents.max(1);
                    let ratio = 1. + (self.index.data.docs.len() as f64 + 1.) / count as f64;
                    (((ratio.to_bits() >> 52) & 0x7ff) as i32 - 1023) as f64
                } else {
                    0.
                };
                (frequency, term.idf, idf, term.word.as_slice())
            }
        };
        let score = match self.scorer {
            Scorer::Bm25Std => {
                factor * bm25_idf * frequency * f64::from(1.2f32 + 1.) / (frequency + self.penalty)
            }
            Scorer::Bm25 => {
                factor * idf * frequency
                    / (frequency
                        + f64::from(1.2f32)
                            * (f64::from(1.0f32 - 0.5f32) + f64::from(0.5f32) * self.average))
            }
            Scorer::TfIdf | Scorer::TfIdfDocNorm => factor * frequency * idf,
            Scorer::DisMax => factor * frequency,
            Scorer::DocScore => 0.,
        };
        let explanation = self.explain.then(|| ScoreExplanation {
            description: match self.scorer {
                Scorer::Bm25Std => format!("{}: ({score:.2} = Weight {factor:.2} * IDF {bm25_idf:.2} * (F {frequency:.2} * (k1 1.2 + 1)) / (F {frequency:.2} + k1 1.2 * (1 - b 0.75 + b 0.75 * Doc Len {} / Average Doc Len {:.2})))", String::from_utf8_lossy(word), self.doc.length(), self.average),
                Scorer::Bm25 if virtual_token => format!("({score:.2} = Weight {factor:.2} * F {} / (F {} + k1 1.2 * (1 - b 0.5 + b 0.5 * Average Len {:.2})))", frequency as usize, frequency as usize, self.average),
                Scorer::Bm25 => format!("({score:.2} = Weight {factor:.2} * IDF {idf:.2} * F {} / (F {} + k1 1.2 * (1 - b 0.5 + b 0.5 * Average Len {:.2})))", frequency as usize, frequency as usize, self.average),
                Scorer::DisMax => format!("DISMAX {score:.2} = Weight {factor:.2} * Frequency {}", frequency as usize),
                _ if virtual_token => format!("(TFIDF {score:.2} = Weight {factor:.2} * Frequency {})", frequency as usize),
                _ => format!("(TFIDF {score:.2} = Weight {factor:.2} * TF {} * IDF {idf:.2})", frequency as usize),
            }, children: Vec::new(),
        });
        Some(Part { score, explanation })
    }
}
impl SearchIndex {
    pub(super) fn score(
        &self,
        doc: &Document,
        terms: &ScoreTerms,
        scorer: Scorer,
        explain: bool,
        vector_only: bool,
    ) -> io::Result<(f64, Option<ScoreExplanation>)> {
        if scorer == Scorer::DocScore {
            let score = doc.docscore();
            return Ok((
                score,
                explain.then(|| ScoreExplanation {
                    description: format!("Document's score is {score:.2}"),
                    children: Vec::new(),
                }),
            ));
        }
        let average = self.data.length as f64 / self.data.docs.len().max(1) as f64;
        let evaluation = Evaluation {
            index: self,
            doc,
            scorer,
            average,
            // TAG-only indexes have no text length. Every document has the
            // average length, so BM25 length normalization is neutral.
            penalty: if average == 0. {
                f64::from(1.2f32)
            } else {
                f64::from(1.2f32)
                    * (f64::from(1.0f32 - 0.75f32)
                        + f64::from(0.75f32 * doc.length() as f32) / average)
            },
            explain,
        };
        let raw = match terms.as_slice() {
            _ if vector_only => Some(evaluation.zero_frequency(1.)),
            [part] => evaluation.part(part),
            _ => evaluation.aggregate(terms, false, false, 1.),
        }
        .unwrap_or(Part {
            score: 0.,
            explanation: None,
        });
        if scorer == Scorer::DisMax {
            return Ok((raw.score, raw.explanation));
        }
        let normalization = match scorer {
            Scorer::TfIdf => doc
                .extras
                .as_ref()
                .and_then(|x| x.frequencies.values().copied().max())
                .unwrap_or(0),
            Scorer::TfIdfDocNorm => doc.length(),
            _ => 1,
        };
        if matches!(scorer, Scorer::TfIdf | Scorer::TfIdfDocNorm)
            && (doc.docscore() == 0. || normalization == 0)
        {
            let description = if doc.docscore() == 0. {
                "Document score is 0"
            } else if scorer == Scorer::TfIdf {
                "Document max frequency is 0"
            } else {
                "Document length is 0"
            };
            return Ok((
                0.,
                explain.then(|| ScoreExplanation {
                    description: description.into(),
                    children: Vec::new(),
                }),
            ));
        }
        let mut score = if normalization == 0 {
            0.
        } else {
            raw.score * doc.docscore() / normalization as f64
        };
        let legacy = matches!(scorer, Scorer::TfIdf | Scorer::TfIdfDocNorm | Scorer::Bm25);
        if legacy && score < 0. {
            let description = if scorer == Scorer::Bm25 {
                format!(
                    "BM25 score of {:.2} is smaller than minimum score {score:.2}",
                    raw.score
                )
            } else {
                format!("TFIDF score of {score:.2} is smaller than minimum score 0.00")
            };
            return Ok((
                0.,
                explain.then(|| ScoreExplanation {
                    description,
                    children: raw.explanation.into_iter().collect(),
                }),
            ));
        }
        let slop = if legacy { evaluation.slop(terms)? } else { 1 };
        score /= slop as f64;
        let explanation = explain.then(||ScoreExplanation {
            description: match scorer {
                Scorer::Bm25Std => format!("Final BM25 : words BM25 {:.2} * document score {:.2}", raw.score, doc.docscore()),
                Scorer::Bm25 => format!("Final BM25 : words BM25 {:.2} * document score {:.2} / slop {slop}", raw.score, doc.docscore()),
                _ => format!("Final TFIDF : words TFIDF {:.2} * document score {:.2} / norm {normalization} / slop {slop}", raw.score, doc.docscore()),
            }, children: raw.explanation.into_iter().collect(),
        });
        Ok((score, explanation))
    }
}
