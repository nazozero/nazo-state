//! Embedded search for a single database owner. Write rules and documents
//! live in the backend. Query accelerators are rebuilt lazily on reopen.
use super::{
    DocumentKind, Field, FieldKind, FieldOptions, QueryOptions, Schema, SearchIndex, SearchMatch,
    ShardStamp, ShardVisit, default_stopwords, invalid, order,
};
use crate::native::NativeBackend;
use std::{collections::BTreeMap, io};

/// Keep one registry per exclusively owned store. Pass its physical backend
/// here, and use database zero for application keys.
#[derive(Default)]
pub struct Indexes(BTreeMap<Vec<u8>, SearchIndex>);

fn edit_catalog<R>(
    db: &impl NativeBackend,
    edit: impl FnOnce(&mut order::Catalog) -> io::Result<R>,
) -> io::Result<R> {
    db.native_search_scope(|read| {
        let mut image = order::Catalog::decode(read.entry(order::CATALOG).map(|row| row.value))?;
        let result = edit(&mut image)?;
        let raw = if image.0.is_empty() && image.1.is_empty() && image.2.is_empty() {
            None
        } else {
            Some(image.encode()?)
        };
        let changes = order::catalog_changes(read, raw.as_deref(), Default::default())?;
        Ok((changes, result))
    })
}

fn schema(name: &[u8], source: &[u8], prefix: &[u8], fields: &[&[u8]]) -> io::Result<Schema> {
    let source = match source {
        b"hash" => DocumentKind::Hash,
        b"json" => DocumentKind::Json,
        _ => return Err(invalid("expected hash or json")),
    };
    let (fields, extra) = fields.as_chunks::<3>();
    if name.is_empty() || fields.is_empty() || !extra.is_empty() {
        return Err(invalid("expected index name and field triples"));
    }
    let fields = fields
        .iter()
        .map(|&[path, alias, kind]| {
            if path.is_empty() || alias.is_empty() {
                return Err(invalid("empty field path or alias"));
            }
            Ok(Field {
                source: path.to_vec(),
                name: alias.to_vec(),
                options: FieldOptions {
                    has_alias: path != alias,
                    ..Default::default()
                },
                kind: match kind {
                    b"text" => FieldKind::Text,
                    b"numeric" => FieldKind::Numeric,
                    b"tag" => FieldKind::Tag(if source == DocumentKind::Hash {
                        b','
                    } else {
                        0
                    }),
                    b"geo" => FieldKind::Geo,
                    _ => return Err(invalid("unknown search field type")),
                },
            })
        })
        .collect::<io::Result<_>>()?;
    Ok(Schema {
        source,
        fields,
        identity: name.to_vec(),
        incarnation: 0,
        prefixes: vec![prefix.to_vec()],
        language: "english".into(),
        stopwords: default_stopwords(),
        options: Default::default(),
        models: Default::default(),
        synonyms: Vec::new(),
    })
}

impl Indexes {
    /// Each field is a triple of source path, query alias and type.
    pub fn create(
        &mut self,
        db: &impl NativeBackend,
        name: &[u8],
        source: &[u8],
        prefix: &[u8],
        fields: &[&[u8]],
    ) -> io::Result<()> {
        let mut schema = schema(name, source, prefix, fields)?;
        let index = edit_catalog(db, |catalog| {
            if catalog.0.iter().any(|(n, _)| n == name) || catalog.1.iter().any(|(n, _)| n == name)
            {
                return Err(invalid("index already exists"));
            }
            schema.incarnation = catalog
                .0
                .iter()
                .map(|(_, s)| s.incarnation)
                .chain([catalog.3])
                .max()
                .unwrap_or_default()
                .checked_add(1)
                .ok_or_else(|| invalid("index identity exhausted"))?;
            let index = SearchIndex::new(schema)?;
            catalog.0.push((name.to_vec(), index.schema().clone()));
            Ok(index)
        })?;
        self.0.insert(name.to_vec(), index);
        Ok(())
    }

    pub fn drop_index(&mut self, db: &impl NativeBackend, name: &[u8]) -> io::Result<()> {
        edit_catalog(db, |catalog| {
            let i = catalog
                .0
                .iter()
                .position(|(n, _)| n == name)
                .ok_or_else(|| invalid("unknown index"))?;
            catalog.0.remove(i);
            catalog.1.retain(|(_, target)| target != name);
            Ok(())
        })?;
        self.0.remove(name);
        Ok(())
    }

    pub fn list(db: &impl NativeBackend) -> io::Result<Vec<Vec<u8>>> {
        let names = db.native_read(order::CATALOG, order::Catalog::decode)??.0;
        Ok(names.into_iter().map(|(name, _)| name).collect())
    }

    /// Return the total count and a ranked page borrowing the refreshed index.
    pub fn search(
        &mut self,
        db: &impl NativeBackend,
        name: &[u8],
        query: &[u8],
        offset: usize,
        limit: usize,
        snapshot: impl FnOnce(&[ShardStamp], &mut ShardVisit<'_>) -> io::Result<Vec<ShardStamp>>,
    ) -> io::Result<(usize, Vec<SearchMatch<'_>>)> {
        if !self.0.contains_key(name) {
            let (_, schema) = db
                .native_read(order::CATALOG, order::Catalog::decode)??
                .0
                .into_iter()
                .find(|(n, _)| n == name)
                .ok_or_else(|| invalid("unknown index"))?;
            self.0.insert(name.to_vec(), SearchIndex::new(schema)?);
        }
        let index = self.0.get_mut(name).unwrap();
        index.refresh_in(db.native_search_cache(), snapshot)?;
        let garbage = index.take_stale_sources();
        if !garbage.is_empty() {
            db.native_search_scope(|read| {
                Ok((
                    order::collect_garbage(read, &garbage, db.native_time_millis())?,
                    (),
                ))
            })?;
        }
        let end = offset.saturating_add(limit);
        let (report, total) = index.query_page(
            query,
            None,
            QueryOptions::default(),
            &[],
            None,
            Some(offset..end),
        )?;
        let mut hits = report.matches;
        if let Some(total) = total {
            return Ok((total, hits));
        }
        // Only order the requested prefix. Sequence is the native tie-break.
        let total = hits.len();
        if report.rank_by_score && offset < total && limit != 0 {
            let compare = |a: &SearchMatch<'_>, b: &SearchMatch<'_>| {
                b.score
                    .total_cmp(&a.score)
                    .then(a.sequence.cmp(&b.sequence))
                    .then(a.identity.cmp(b.identity))
            };
            if end < total {
                hits.select_nth_unstable_by(end, compare);
            }
            hits[..end.min(total)].sort_unstable_by(compare);
        }
        hits.truncate(end);
        hits.drain(..offset.min(hits.len()));
        Ok((total, hits))
    }
}
