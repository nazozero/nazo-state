//! Reconstruct offsets only for queries that need them. The committed column
//! projection remains the sole stored copy of tokenizable document content.
use super::{Document, DocumentKind, FieldKind, SearchIndex, projection, text};
use serde_json::Value;
use std::{borrow::Cow, io};

pub(super) fn visit(
    index: &SearchIndex,
    doc: &Document,
    stems: bool,
    mut visit: impl FnMut(Vec<u8>, Option<Vec<u8>>, Option<Vec<u8>>, usize) -> io::Result<()>,
) -> io::Result<()> {
    let Some(projection) = doc.raw().map(AsRef::as_ref) else {
        return Ok(());
    };
    let indexing = projection::indexing_options(projection)?;
    let columns = projection::columns(projection)?;
    let language = columns
        .iter()
        .find(|column| column.index == projection::METADATA)
        .map(|column| projection::metadata(column.value))
        .transpose()?
        .and_then(|metadata| metadata.language);
    let document_stemmer = language.map(text::stemmer).transpose()?;
    let stemmer = document_stemmer.as_ref().unwrap_or(&index.stemmer);
    let mut position = 0usize;
    for column in columns {
        if column
            .expires
            .is_some_and(|deadline| doc.field_deadline().is_none_or(|live| deadline < live))
        {
            continue;
        }
        let Some(field) = index.schema.fields.get(column.index) else {
            continue;
        };
        if field.options.noindex || !matches!(field.kind, FieldKind::Text) {
            continue;
        }
        let values: Vec<Cow<'_, [u8]>> = if index.schema.source == DocumentKind::Hash {
            vec![Cow::Borrowed(column.value)]
        } else {
            let mut values = Vec::new();
            for value in
                serde_json::from_slice::<Vec<Value>>(column.value).map_err(io::Error::other)?
            {
                match value {
                    Value::String(value) => values.push(Cow::Owned(value.into_bytes())),
                    Value::Array(items) => {
                        for item in items {
                            if let Value::String(value) = item {
                                values.push(Cow::Owned(value.into_bytes()));
                            }
                        }
                    }
                    _ => {}
                }
            }
            values
        };
        for (value_index, value) in values.into_iter().enumerate() {
            if value_index != 0 {
                position = position.saturating_add(100);
            }
            for raw in text::tokens_for(*stemmer, &value) {
                let word = text::lowercase(&raw);
                if *stemmer != text::Language::Chinese && index.stopwords.contains(&word) {
                    continue;
                }
                let stem =
                    (stems && !field.options.nostem && word.len() >= indexing.min_stem as usize)
                        .then(|| text::stem(stemmer, &word))
                        .flatten();
                let phonetic = (stems
                    && field.options.phonetic
                    && word.len() >= indexing.min_phonetic as usize)
                    .then(|| text::phonetic(&word))
                    .flatten();
                visit(word, stem, phonetic, position)?;
                position = position.saturating_add(1);
            }
        }
    }
    Ok(())
}
