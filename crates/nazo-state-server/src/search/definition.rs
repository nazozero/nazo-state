use super::{Cursor, invalid};
use nazo_state::native::search::{
    Algorithm, DocumentKind, Field, FieldKind, FieldOptions, Metric, Precision, Schema,
    VectorField, default_stopwords,
};
use std::io;

pub(super) fn parse(name: &[u8], mut c: Cursor<'_>) -> io::Result<Schema> {
    let mut source = DocumentKind::Hash;
    let mut prefixes = vec![Vec::new()];
    let mut language = "english".to_owned();
    let mut stopwords = default_stopwords();
    let mut options = nazo_state::native::search::IndexOptions::default();
    while !c.eat(b"SCHEMA") {
        let argument = c.get()?;
        if argument.eq_ignore_ascii_case(b"ON") {
            source = document_kind(&mut c)?;
        } else if argument.eq_ignore_ascii_case(b"LANGUAGE") {
            language = std::str::from_utf8(c.get()?)
                .map_err(|_| invalid("SEARCH_ADD_ARGS Invalid language"))?
                .to_owned();
        } else if argument.eq_ignore_ascii_case(b"LANGUAGE_FIELD") {
            options.language_field = Some(c.get()?.to_vec());
        } else if argument.eq_ignore_ascii_case(b"SCORE_FIELD") {
            options.score_field = Some(c.get()?.to_vec());
        } else if argument.eq_ignore_ascii_case(b"PAYLOAD_FIELD") {
            options.payload_field = Some(c.get()?.to_vec());
        } else if argument.eq_ignore_ascii_case(b"SCORE") {
            options.default_score = default_score(&mut c)?;
        } else if argument.eq_ignore_ascii_case(b"FILTER") {
            options.filter = Some(nazo_state::native::search::Filter::new(c.get()?.to_vec())?);
        } else if argument.eq_ignore_ascii_case(b"TEMPORARY") {
            options.temporary_seconds = temporary_seconds(&mut c)?;
        } else if argument.eq_ignore_ascii_case(b"STOPWORDS") {
            options.custom_stopwords = true;
            stopwords = byte_list(&mut c, Some(65536))?;
        } else if argument.eq_ignore_ascii_case(b"PREFIX") {
            prefixes = byte_list(&mut c, None)?;
        } else if argument.eq_ignore_ascii_case(b"NOOFFSETS") {
            options.no_offsets = true;
            options.no_highlight = true;
        } else if argument.eq_ignore_ascii_case(b"NOHL") {
            options.no_highlight = true;
        } else if argument.eq_ignore_ascii_case(b"NOFIELDS") {
            options.no_fields = true;
        } else if argument.eq_ignore_ascii_case(b"NOFREQS") {
            options.no_frequencies = true;
        } else if argument.eq_ignore_ascii_case(b"MAXTEXTFIELDS") {
            options.max_text_fields = true;
        } else if argument.eq_ignore_ascii_case(b"SKIPINITIALSCAN") {
            options.skip_initial_scan = true;
        } else if argument.eq_ignore_ascii_case(b"NOSCOREIDX")
            || argument.eq_ignore_ascii_case(b"ASYNC")
        {
            // The reference accepts these historical indexing execution hints.
        } else {
            return Err(invalid(format!(
                "SEARCH_ARG_UNRECOGNIZED Unknown argument `{}`",
                String::from_utf8_lossy(argument)
            )));
        }
    }
    if options.no_fields && options.max_text_fields {
        return Err(invalid(
            "SEARCH_QUERY_BAD MAXTEXTFIELDS cannot be used with NOFIELDS",
        ));
    }
    let mut schema = Schema {
        options,
        identity: name.to_vec(),
        incarnation: super::catalog::new_identity()?,
        language,
        stopwords,
        models: Default::default(),
        synonyms: Vec::new(),
        source,
        prefixes,
        fields: Vec::new(),
    };
    fields(name, &mut c, &mut schema)?;
    Ok(schema)
}
pub(super) fn fields(name: &[u8], c: &mut Cursor<'_>, schema: &mut Schema) -> io::Result<()> {
    let source = schema.source;
    if !c.more() {
        return Err(invalid("ERR missing schema fields"));
    }
    let mut aliases = schema.fields.iter().any(|field| field.options.has_alias);
    while c.more() {
        let src = c.get()?;
        let has_alias = c.eat(b"AS");
        aliases |= has_alias;
        let alias = if has_alias { c.get()? } else { src };
        let mut kind = field_kind(c, source, src)?;
        let path = if source == DocumentKind::Json {
            match nazo_state::native::DocumentPath::parse(src) {
                Ok(path) if src.starts_with(b"$") && !path.computed() => Some(path),
                _ => {
                    return Err(invalid(format!(
                        "SEARCH_PATH_BAD Invalid JSONPath '{}' in attribute '{}' in index '{}'",
                        String::from_utf8_lossy(src),
                        String::from_utf8_lossy(alias),
                        String::from_utf8_lossy(name)
                    )));
                }
            }
        } else {
            None
        };
        if schema.fields.iter().any(|f| f.name == alias) {
            return Err(invalid(format!(
                "SEARCH_QUERY_BAD Duplicate field in schema - {}",
                String::from_utf8_lossy(alias)
            )));
        }
        let mut options = FieldOptions {
            has_alias,
            ..Default::default()
        };
        loop {
            if c.eat(b"SORTABLE") {
                options.sortable = true;
                let unf = c.eat(b"UNF");
                options.unnormalized = matches!(kind, FieldKind::Numeric) || unf;
            } else if matches!(kind, FieldKind::Tag(_)) && c.eat(b"SEPARATOR") {
                kind = FieldKind::Tag(tag_separator(c)?);
            } else if !(matches!(kind, FieldKind::GeoShape(_))
                && (options.sortable || options.noindex))
                && c.eat(b"INDEXMISSING")
            {
                options.index_missing = true;
            } else if matches!(kind, FieldKind::Text | FieldKind::Tag(_)) && c.eat(b"INDEXEMPTY") {
                options.index_empty = true;
            } else if c.eat(b"NOINDEX") {
                options.noindex = true;
            } else if matches!(kind, FieldKind::Text) && c.eat(b"NOSTEM") {
                options.nostem = true;
            } else if matches!(kind, FieldKind::Text) && c.eat(b"PHONETIC") {
                phonetic_matcher(c)?;
                options.phonetic = true;
            } else if matches!(kind, FieldKind::Tag(_)) && c.eat(b"CASESENSITIVE") {
                options.case_sensitive = true;
            } else if matches!(kind, FieldKind::Text) && c.eat(b"WEIGHT") {
                options.weight = std::str::from_utf8(c.get()?)
                    .ok()
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|n| n.is_finite() && *n >= 0.)
                    .ok_or_else(|| invalid("ERR invalid text weight"))?;
            } else {
                break;
            }
        }
        if options.noindex && options.index_missing {
            return Err(invalid(format!(
                "SEARCH_PARSE_ARGS 'Field cannot be defined with both `NOINDEX` and `INDEXMISSING` `{}` '",
                String::from_utf8_lossy(alias)
            )));
        }
        options.undefined_order = aliases
            && matches!(kind, FieldKind::Text)
            && !options.noindex
            && !schema.options.no_offsets
            && path.as_ref().is_some_and(|path| !path.has_defined_order());
        schema.fields.push(Field {
            options,
            source: src.to_vec(),
            name: alias.to_vec(),
            kind,
        });
        if schema.fields.len() > 1024 {
            return Err(invalid("ERR too many schema fields"));
        }
    }
    Ok(())
}

fn validate_vector_options(
    algorithm: Algorithm,
    precision: Option<Precision>,
    compressed: bool,
    threshold: Option<usize>,
) -> io::Result<()> {
    if algorithm == Algorithm::Vamana
        && precision.is_some_and(|p| !matches!(p, Precision::Float16 | Precision::Float32))
    {
        return Err(invalid(
            "SEARCH_PARSE_ARGS Not supported data type is given. Expected: FLOAT16, FLOAT32",
        ));
    }
    if threshold.is_some() && !compressed {
        return Err(invalid(
            "SEARCH_QUERY_BAD TRAINING_THRESHOLD is irrelevant when compression was not requested",
        ));
    }
    if algorithm == Algorithm::Vamana && threshold.is_some_and(|n| n < 1024) {
        return Err(invalid(
            "SEARCH_PARSE_ARGS Invalid TRAINING_THRESHOLD: cannot be lower than DEFAULT_BLOCK_SIZE (1024)",
        ));
    }
    if compressed && !matches!(precision, Some(Precision::Float32 | Precision::Float16)) {
        return Err(invalid("ERR compression requires FLOAT32 or FLOAT16"));
    }
    if threshold == Some(0) {
        return Err(invalid("ERR invalid vector training threshold"));
    }
    Ok(())
}

fn vector(c: &mut Cursor<'_>) -> io::Result<VectorField> {
    let algorithm = if c.eat(b"FLAT") {
        Algorithm::Flat
    } else if c.eat(b"SVS-VAMANA") {
        Algorithm::Vamana
    } else if c.eat(b"HNSW") {
        Algorithm::Hnsw
    } else {
        return Err(invalid("ERR unsupported vector index algorithm"));
    };
    let n = c.number()?;
    let end = c.end(n)?;
    if !n.is_multiple_of(2) {
        return Err(invalid("ERR invalid vector parameter count"));
    }
    let (mut precision, mut dim, mut metric) = (None, None, None);
    let mut m = if algorithm == Algorithm::Vamana {
        32
    } else {
        16
    };
    let mut ef_build = 200;
    let mut ef_search = if algorithm == Algorithm::Hnsw {
        256
    } else {
        10
    };
    let (mut compressed, mut threshold) = (false, None);
    while c.i < end {
        if c.eat(b"TYPE") {
            precision = Some(vector_precision(c)?);
        } else if c.eat(b"DISTANCE_METRIC") {
            metric = Some(vector_metric(c)?);
        } else if algorithm != Algorithm::Flat && c.eat(b"COMPRESSION") {
            compression(c, algorithm)?;
            compressed = true;
        } else if algorithm != Algorithm::Flat && c.eat(b"TRAINING_THRESHOLD") {
            threshold = Some(c.number()?);
        } else if c.eat(b"DIM") {
            dim = Some(c.number()?);
        } else if algorithm == Algorithm::Vamana && c.eat(b"GRAPH_MAX_DEGREE") {
            m = c.number()?;
        } else if algorithm == Algorithm::Vamana && c.eat(b"CONSTRUCTION_WINDOW_SIZE") {
            ef_build = c.number()?;
        } else if algorithm == Algorithm::Vamana && c.eat(b"SEARCH_WINDOW_SIZE") {
            ef_search = c.number()?;
        } else if algorithm == Algorithm::Hnsw && c.eat(b"M") {
            m = c.number()?;
        } else if algorithm == Algorithm::Hnsw && c.eat(b"EF_CONSTRUCTION") {
            ef_build = c.number()?;
        } else if algorithm == Algorithm::Hnsw && c.eat(b"EF_RUNTIME") {
            ef_search = c.number()?;
        } else {
            return Err(invalid("ERR unsupported vector index parameter"));
        }
    }
    validate_vector_options(algorithm, precision, compressed, threshold)?;
    Ok(VectorField {
        algorithm,
        training: compressed.then(|| threshold.unwrap_or(10240)),
        dim: dim.ok_or_else(|| invalid("ERR vector DIM required"))?,
        metric: metric.ok_or_else(|| invalid("ERR vector DISTANCE_METRIC required"))?,
        precision: precision.ok_or_else(|| invalid("ERR vector TYPE required"))?,
        m,
        ef_build,
        ef_search,
    })
}

fn document_kind(c: &mut Cursor<'_>) -> io::Result<DocumentKind> {
    Ok(if c.eat(b"HASH") {
        DocumentKind::Hash
    } else if c.eat(b"JSON") {
        DocumentKind::Json
    } else {
        return Err(invalid("SEARCH_ADD_ARGS Invalid index type"));
    })
}

fn field_kind(c: &mut Cursor<'_>, source: DocumentKind, src: &[u8]) -> io::Result<FieldKind> {
    Ok(if c.eat(b"TEXT") {
        FieldKind::Text
    } else if c.eat(b"NUMERIC") {
        FieldKind::Numeric
    } else if c.eat(b"GEO") {
        FieldKind::Geo
    } else if c.eat(b"GEOSHAPE") {
        use nazo_state::native::search::Coordinates;
        let coordinates = if c.eat(b"FLAT") {
            Coordinates::Flat
        } else {
            c.eat(b"SPHERICAL");
            Coordinates::Spherical
        };
        FieldKind::GeoShape(coordinates)
    } else if c.eat(b"TAG") {
        let sep = if c.eat(b"SEPARATOR") {
            tag_separator(c)?
        } else if source == DocumentKind::Hash {
            b','
        } else {
            0
        };
        FieldKind::Tag(sep)
    } else if c.eat(b"VECTOR") {
        FieldKind::Vector(vector(c)?)
    } else {
        return Err(invalid(if c.more() {
            "ERR unsupported search field type".into()
        } else {
            format!(
                "SEARCH_PARSE_ARGS Field `{}` does not have a type",
                String::from_utf8_lossy(src)
            )
        }));
    })
}

fn vector_precision(c: &mut Cursor<'_>) -> io::Result<Precision> {
    Ok(if c.eat(b"FLOAT32") {
        Precision::Float32
    } else if c.eat(b"FLOAT64") {
        Precision::Float64
    } else if c.eat(b"FLOAT16") {
        Precision::Float16
    } else if c.eat(b"BFLOAT16") {
        Precision::BFloat16
    } else if c.eat(b"INT8") {
        Precision::Int8
    } else if c.eat(b"UINT8") {
        Precision::Uint8
    } else {
        return Err(invalid("ERR invalid vector data type"));
    })
}

fn vector_metric(c: &mut Cursor<'_>) -> io::Result<Metric> {
    Ok(if c.eat(b"L2") {
        Metric::L2
    } else if c.eat(b"IP") {
        Metric::Ip
    } else if c.eat(b"COSINE") {
        Metric::Cosine
    } else {
        return Err(invalid("ERR invalid vector metric"));
    })
}

fn default_score(c: &mut Cursor<'_>) -> io::Result<u64> {
    let score = std::str::from_utf8(c.get()?)
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|score| !(*score < 0. || *score > 1.))
        .ok_or_else(|| invalid("SEARCH_ADD_ARGS Invalid score"))?;
    Ok(score.to_bits())
}

fn temporary_seconds(c: &mut Cursor<'_>) -> io::Result<Option<i64>> {
    let seconds = std::str::from_utf8(c.get()?)
        .ok()
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| invalid("SEARCH_PARSE_ARGS Bad arguments for TEMPORARY: Could not convert argument to expected type"))?;
    // RDB encodes the interval in signed milliseconds.
    if seconds.checked_mul(1000).is_none()
        || (seconds > 0
            && std::time::Instant::now()
                .checked_add(std::time::Duration::from_secs(seconds as u64))
                .is_none())
    {
        return Err(invalid(
            "SEARCH_PARSE_ARGS TEMPORARY exceeds supported deadline",
        ));
    }
    Ok((seconds != -1).then_some(seconds))
}

fn phonetic_matcher(c: &mut Cursor<'_>) -> io::Result<()> {
    let matcher = c.get()?;
    if ![b"dm:en".as_slice(), b"dm:fr", b"dm:pt", b"dm:es"].contains(&matcher) {
        return Err(invalid(
            "SEARCH_QUERY_BAD Matcher Format: <2 chars algorithm>:<2 chars language>. Support algorithms: double metaphone (dm). Supported languages: English (en), French (fr), Portuguese (pt) and Spanish (es)",
        ));
    }
    Ok(())
}

fn compression(c: &mut Cursor<'_>, algorithm: Algorithm) -> io::Result<()> {
    let value = c.get()?;
    let modes: &[&[u8]] = if algorithm == Algorithm::Hnsw {
        &[b"SQ8"]
    } else {
        &[
            b"LVQ4",
            b"LVQ8",
            b"LVQ4x4",
            b"LVQ4x8",
            b"LVQ8x8",
            b"LeanVec4x8",
            b"LeanVec8x8",
        ]
    };
    if !modes.iter().any(|m| value.eq_ignore_ascii_case(m)) {
        return Err(invalid("ERR unsupported vector compression"));
    }
    Ok(())
}

fn byte_list(c: &mut Cursor<'_>, limit: Option<usize>) -> io::Result<Vec<Vec<u8>>> {
    let n = c.number()?;
    c.end(n)?;
    if limit.is_some_and(|limit| n > limit) {
        return Err(invalid("ERR stopword limit exceeded"));
    }
    (0..n).map(|_| c.get().map(<[u8]>::to_vec)).collect()
}

fn tag_separator(c: &mut Cursor<'_>) -> io::Result<u8> {
    match c.get()? {
        [separator] => Ok(*separator),
        _ => Err(invalid("ERR invalid TAG separator")),
    }
}
