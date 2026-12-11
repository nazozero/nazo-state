use super::*;
use crate::{
    ByteStore,
    native::{Native, NativeBackend},
};

const COUNTS: &[usize] = &[0, 1, 2, 8, 9, 11, 12, 17, 64, 1024];

fn field(index: usize, kind: FieldKind, source: DocumentKind) -> Field {
    let name = format!("f{index}").into_bytes();
    Field {
        source: match source {
            DocumentKind::Hash => name.clone(),
            DocumentKind::Json => format!(
                "$.f{index}{}",
                if matches!(kind, FieldKind::Vector(_)) {
                    "[*]"
                } else {
                    ""
                }
            )
            .into_bytes(),
        },
        name,
        options: FieldOptions {
            noindex: matches!(kind, FieldKind::Text),
            ..Default::default()
        },
        kind,
    }
}

fn vector_kind(algorithm: Algorithm) -> FieldKind {
    FieldKind::Vector(VectorField {
        algorithm,
        metric: Metric::L2,
        precision: Precision::Float64,
        dim: 2,
        m: 4,
        ef_build: 16,
        ef_search: 16,
        training: None,
    })
}

fn schema(kinds: Vec<FieldKind>, source: DocumentKind) -> Schema {
    Schema {
        options: Default::default(),
        identity: b"vector-fields".to_vec(),
        incarnation: 1,
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms: Vec::new(),
        source,
        prefixes: vec![b"d:".to_vec()],
        fields: kinds
            .into_iter()
            .enumerate()
            .map(|(i, kind)| field(i, kind, source))
            .collect(),
    }
}

fn fields(count: usize, algorithm: Algorithm, source: DocumentKind) -> Schema {
    let mut kinds = Vec::new();
    if count == 0 {
        kinds.push(FieldKind::Text);
    }
    for _ in 0..count {
        // Sparse schema IDs catch accidental Vec-position lookups. The
        // maximum-field case uses all 1024 permitted schema slots.
        if count <= 64 {
            kinds.push(FieldKind::Text);
        }
        kinds.push(vector_kind(algorithm));
    }
    schema(kinds, source)
}

fn coordinates(field: usize, shift: i32, source: DocumentKind) -> Vec<f64> {
    let x = field as f64 + 1. + f64::from(shift);
    let mut values = vec![x, -x];
    if source == DocumentKind::Json {
        values.extend([x + 100., -x - 100.]);
    }
    values
}

fn write_document(
    store: &ByteStore,
    schema: &Schema,
    key: &[u8],
    shift: i32,
    omitted: Option<usize>,
) -> Vec<u8> {
    let native = Native::new(store);
    match schema.source {
        DocumentKind::Hash => {
            // Keep the source alive even after its only indexed field is removed.
            let mut values = vec![(b"keep".to_vec(), b"present".to_vec())];
            for (i, field) in schema.fields.iter().enumerate().rev() {
                if omitted == Some(i) {
                    native.hdel(key, &[field.source.as_slice()]).unwrap();
                    continue;
                }
                let value = match field.kind {
                    FieldKind::Vector(_) => coordinates(i, shift, schema.source)
                        .into_iter()
                        .flat_map(f64::to_le_bytes)
                        .collect(),
                    FieldKind::GeoShape(_) => b"invalid geometry".to_vec(),
                    _ => b"padding".to_vec(),
                };
                values.push((field.source.clone(), value));
            }
            let borrowed = values
                .iter()
                .map(|(name, value)| (name.as_slice(), value.as_slice()))
                .collect::<Vec<_>>();
            native.hset_multiple(key, &borrowed).unwrap();
        }
        DocumentKind::Json => {
            let mut object = serde_json::Map::new();
            object.insert("keep".into(), Value::String("present".into()));
            for (i, field) in schema.fields.iter().enumerate().rev() {
                if omitted == Some(i) {
                    continue;
                }
                let value = match field.kind {
                    FieldKind::Vector(_) => Value::Array(
                        coordinates(i, shift, schema.source)
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|row| Value::Array(row.iter().copied().map(Value::from).collect()))
                            .collect(),
                    ),
                    FieldKind::GeoShape(_) => Value::String("invalid geometry".into()),
                    _ => Value::String("padding".into()),
                };
                object.insert(format!("f{i}"), value);
            }
            native
                .json_set(
                    key,
                    &DocumentPath::parse(b"$").unwrap(),
                    &serde_json::to_vec(&object).unwrap(),
                    json::JsonSetMode::Set,
                )
                .unwrap();
        }
    }
    store.native_read(key, |raw| raw.unwrap().to_vec()).unwrap()
}

fn expected_fields(schema: &Schema, shift: i32) -> BTreeMap<usize, Vec<f64>> {
    schema
        .fields
        .iter()
        .enumerate()
        .filter(|(_, field)| matches!(field.kind, FieldKind::Vector(_)))
        .map(|(i, _)| (i, coordinates(i, shift, schema.source)))
        .collect()
}

fn assert_fields(document: &Document, expected: &BTreeMap<usize, Vec<f64>>, limit: usize) {
    assert_eq!(
        document.vectors.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        expected.keys().copied().collect::<Vec<_>>()
    );
    for field in (0..limit + 2).chain([usize::MAX]) {
        let bits = |values: &[f64]| {
            values
                .iter()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            document.vector(field).map(bits),
            expected.get(&field).map(|values| bits(values)),
            "field {field}"
        );
    }
}

#[test]
fn vector_fields_keep_schema_order_lookup_bits_budget_and_projection() {
    const {
        assert!(
            std::mem::size_of::<Box<[(usize, Arc<[f64]>)]>>()
                <= std::mem::size_of::<BTreeMap<usize, Arc<[f64]>>>()
        );
    }
    for source in [DocumentKind::Hash, DocumentKind::Json] {
        for &count in COUNTS {
            let schema = fields(count, Algorithm::Flat, source);
            let index = SearchIndex::new(schema.clone()).unwrap();
            let store = ByteStore::new(1);
            let raw = write_document(&store, &schema, b"d:one", 0, None);
            let captured =
                projection::capture(&schema, b"d:one", &raw, 0, IndexingOptions::default())
                    .unwrap();
            let expected = expected_fields(&schema, 0);
            // Both legacy native input and a persisted projection must produce
            // the same private rows without altering either source image.
            for input in [raw.as_slice(), captured.as_slice()] {
                let (document, warnings) =
                    index.parse_document(0, b"d:one", Arc::from(input)).unwrap();
                let document = document.unwrap();
                assert!(warnings.is_empty());
                assert_fields(&document, &expected, schema.fields.len());
                assert_eq!(document.raw.as_ref(), captured.as_slice());
                let rows = if source == DocumentKind::Json { 2 } else { 1 };
                assert_eq!(
                    document.bytes,
                    256 + captured.len() * 2
                        + b"d:one".len()
                        + count * rows * (128 + 2 * 12 + 4 * 16)
                );
                if count == 0 {
                    assert!(document.vectors.is_empty());
                }
            }
            assert_eq!(
                store
                    .native_read(b"d:one", |value| value.unwrap().to_vec())
                    .unwrap(),
                raw
            );
        }
    }
}

#[test]
fn vector_fields_keep_geometry_failure_prefix_and_full_conversion_charge() {
    for source in [DocumentKind::Hash, DocumentKind::Json] {
        for &count in &[0, 1, 2, 8, 9, 11, 12, 17, 64, 1023] {
            for at in [0, count / 2, count] {
                let mut kinds = vec![vector_kind(Algorithm::Flat); count];
                kinds.insert(at, FieldKind::GeoShape(Coordinates::Flat));
                let schema = schema(kinds, source);
                let index = SearchIndex::new(schema.clone()).unwrap();
                let store = ByteStore::new(1);
                let raw = write_document(&store, &schema, b"d:one", 0, None);
                let (document, warnings) =
                    index.parse_document(0, b"d:one", Arc::from(raw)).unwrap();
                let document = document.unwrap();
                assert_eq!(warnings.len(), 1);
                assert_eq!(warnings[0].field, at);
                assert!(
                    warnings[0]
                        .message
                        .starts_with("SEARCH_VALUE_BAD Error indexing geoshape:")
                );
                let mut expected = expected_fields(&schema, 0);
                expected.retain(|field, _| *field < at);
                assert_fields(&document, &expected, schema.fields.len());
                let rows = if source == DocumentKind::Json { 2 } else { 1 };
                assert_eq!(
                    document.bytes,
                    256 + document.raw.len() * 2
                        + b"d:one".len()
                        + count * rows * (128 + 2 * 12 + 4 * 16)
                );
            }
        }
    }
}

fn install(store: &ByteStore, schema: &Schema) {
    let image = serde_json::to_vec(&(
        vec![(schema.identity.clone(), schema)],
        Vec::<(Vec<u8>, Vec<u8>)>::new(),
        Vec::<(Vec<u8>, Vec<Vec<u8>>)>::new(),
    ))
    .unwrap();
    store
        .native_search_scope(|read| {
            Ok((
                order::catalog_changes(read, Some(&image), Default::default())?,
                (),
            ))
        })
        .unwrap();
}

fn refresh(index: &mut SearchIndex, store: &ByteStore) {
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
}

struct OldDocument<'a> {
    name: &'a [u8],
    sequence: u64,
    vectors: BTreeMap<usize, Arc<[f64]>>,
}

fn old_projected_fields<'a>(schema: &Schema, document: &'a Document) -> OldDocument<'a> {
    // Rebuild the old BTreeMap from persisted columns, independently of the
    // candidate's field sequence, lookup helper and moved graph markers.
    let mut vectors = BTreeMap::new();
    let mut bytes = 0;
    for column in projection::columns(&document.raw).unwrap() {
        let Some(field) = schema.fields.get(column.index) else {
            continue;
        };
        let FieldKind::Vector(vector) = field.kind else {
            continue;
        };
        if field.options.noindex {
            continue;
        }
        let coordinates = match schema.source {
            DocumentKind::Hash => vector.precision.decode(column.value, vector.dim).unwrap(),
            DocumentKind::Json => vector
                .json_vectors(
                    column.index,
                    &projection::json_values(column.value).unwrap(),
                    &mut bytes,
                )
                .unwrap(),
        };
        if !coordinates.is_empty() {
            vectors.insert(column.index, Arc::from(coordinates));
        }
    }
    OldDocument {
        name: &document.name,
        sequence: document.order,
        vectors,
    }
}

fn old_full_sort<'a>(
    documents: &[OldDocument<'a>],
    field: usize,
    vector: VectorField,
    query: &[f64],
) -> Vec<(&'a [u8], f64)> {
    let mut scored = Vec::new();
    for document in documents {
        let Some(coordinates) = document.vectors.get(&field) else {
            continue;
        };
        let mut rows = coordinates.chunks_exact(vector.dim);
        let mut distance = vector
            .metric
            .distance(vector.precision, query, rows.next().unwrap());
        for row in rows {
            let next = vector.metric.distance(vector.precision, query, row);
            if next.total_cmp(&distance).is_lt() {
                distance = next;
            }
        }
        scored.push((document.name, document.sequence, distance));
    }
    scored.sort_unstable_by(|a, b| a.2.total_cmp(&b.2).then(a.1.cmp(&b.1)).then(a.0.cmp(b.0)));
    scored
        .into_iter()
        .take(2)
        .map(|(name, _, distance)| (name, distance))
        .collect()
}

fn check_live_fields(
    index: &SearchIndex,
    schema: &Schema,
    algorithm: Algorithm,
    a: Option<(i32, Option<usize>)>,
) {
    let expected = expected_fields(schema, 0);
    let original = index
        .data
        .docs
        .values()
        .map(|document| old_projected_fields(schema, document))
        .collect::<Vec<_>>();
    assert_eq!(index.documents(), 1 + usize::from(a.is_some()));
    for (key, shift, omitted) in std::iter::once((b"d:b".as_slice(), 10, None))
        .chain(a.map(|(shift, omitted)| (b"d:a".as_slice(), shift, omitted)))
    {
        let document = index.data.docs.get(key).unwrap();
        let mut wanted = expected_fields(schema, shift);
        if let Some(field) = omitted {
            wanted.remove(&field);
        }
        if algorithm != Algorithm::Flat {
            for values in wanted.values_mut() {
                values.clear();
            }
        }
        assert_fields(document, &wanted, schema.fields.len());
        if expected.is_empty() {
            assert!(document.vectors.is_empty());
        }
    }
    for (&field, rows) in &expected {
        let blob = rows[..2]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect::<Vec<_>>();
        let hits = index
            .query_with_options(
                b"*",
                Some(Knn {
                    field: &schema.fields[field].name,
                    blob: &blob,
                    count: 2,
                    ef: Some(16),
                    range: None,
                }),
                QueryOptions::default(),
            )
            .unwrap();
        let mut wanted = vec![(b"d:b".as_slice(), 200f64)];
        if let Some((shift, omitted)) = a
            && omitted != Some(field)
        {
            wanted.push((b"d:a", 2. * f64::from(shift * shift)));
        }
        wanted.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(b.0)));
        let FieldKind::Vector(vector) = schema.fields[field].kind else {
            unreachable!()
        };
        // The graph fixtures have at most four points and an exhaustive window.
        // This lifecycle check does not replace the general old-graph oracle.
        let old = old_full_sort(&original, field, vector, &rows[..2]);
        assert_eq!(old, wanted);
        assert_eq!(hits.len(), wanted.len());
        for (hit, (name, distance)) in hits.iter().zip(&wanted) {
            assert_eq!(hit.name, *name);
            assert_eq!(hit.distance.unwrap().to_bits(), distance.to_bits());
        }
        if algorithm != Algorithm::Flat {
            let points = if schema.source == DocumentKind::Json {
                2
            } else {
                1
            };
            assert_eq!(
                index.data.mutable_graphs[&field].len(),
                points * wanted.len()
            );
        }
    }
}

#[test]
fn vector_fields_update_remove_and_reinsert_all_graph_markers() {
    for source in [DocumentKind::Hash, DocumentKind::Json] {
        for algorithm in [Algorithm::Flat, Algorithm::Hnsw, Algorithm::Vamana] {
            for &count in COUNTS {
                let schema = fields(count, algorithm, source);
                let store = ByteStore::new(1);
                install(&store, &schema);
                let mut index = SearchIndex::new(schema.clone()).unwrap();
                write_document(&store, &schema, b"d:a", 0, None);
                write_document(&store, &schema, b"d:b", 10, None);
                refresh(&mut index, &store);
                check_live_fields(&index, &schema, algorithm, Some((0, None)));
                let middle = expected_fields(&schema, 0).keys().copied().nth(count / 2);
                write_document(&store, &schema, b"d:a", 20, middle);
                refresh(&mut index, &store);
                check_live_fields(&index, &schema, algorithm, Some((20, middle)));
                write_document(&store, &schema, b"d:a", -3, None);
                refresh(&mut index, &store);
                check_live_fields(&index, &schema, algorithm, Some((-3, None)));
                assert!(Native::new(&store).del(b"d:a").unwrap());
                refresh(&mut index, &store);
                check_live_fields(&index, &schema, algorithm, None);
                assert!(Native::new(&store).del(b"d:b").unwrap());
                refresh(&mut index, &store);
                assert_eq!(index.documents(), 0);
                assert!(
                    index
                        .data
                        .mutable_graphs
                        .values()
                        .all(|graph| graph.len() == 0)
                );
            }
        }
    }
}

#[test]
fn vector_conversion_error_still_precedes_geometry_prefix_publication() {
    let schema = schema(
        vec![
            FieldKind::GeoShape(Coordinates::Flat),
            vector_kind(Algorithm::Flat),
            vector_kind(Algorithm::Flat),
        ],
        DocumentKind::Hash,
    );
    let store = ByteStore::new(1);
    write_document(&store, &schema, b"d:one", 0, None);
    Native::new(&store)
        .hset(b"d:one", &schema.fields[2].source, b"bad")
        .unwrap();
    let raw = store
        .native_read(b"d:one", |value| value.unwrap().to_vec())
        .unwrap();
    let index = SearchIndex::new(schema).unwrap();
    let error = match index.parse_document(0, b"d:one", Arc::from(raw)) {
        Ok(_) => panic!("malformed vector must reject the document"),
        Err(error) => error,
    };
    let rejection = error
        .get_ref()
        .unwrap()
        .downcast_ref::<statistics::Rejection>()
        .unwrap();
    assert_eq!(rejection.field, 2);
    assert_eq!(
        rejection.message,
        "SEARCH_VECTOR_BLOB_SIZE_MISMATCH Could not add vector with blob size 3 (expected size 16)"
    );
}
