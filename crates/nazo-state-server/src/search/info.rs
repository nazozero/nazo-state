//! Schema and live index statistics. Index refresh is synchronous.
use super::header;
use crate::{
    resp::{bulk, int},
    resp_codec::RespVersion,
};
use nazo_state::native::search::{
    Algorithm, DocumentKind, FieldKind, Metric, Precision, SearchIndex,
};

fn simple(out: &mut Vec<u8>, value: &[u8]) {
    out.push(b'+');
    out.extend(
        value
            .iter()
            .map(|&c| if matches!(c, b'\r' | b'\n') { b' ' } else { c }),
    );
    out.extend_from_slice(b"\r\n");
}
fn pair(out: &mut Vec<u8>, key: &[u8], value: &[u8]) {
    simple(out, key);
    simple(out, value);
}
fn number(out: &mut Vec<u8>, key: &[u8], value: usize) {
    simple(out, key);
    int(out, value as i64);
}
fn map(out: &mut Vec<u8>, modern: bool, pairs: usize) {
    header(
        out,
        if modern { b'%' } else { b'*' },
        if modern { pairs } else { pairs * 2 },
    );
}
fn one(out: &mut Vec<u8>, modern: bool) {
    if modern {
        out.extend_from_slice(b",1\r\n");
    } else {
        bulk(out, Some(b"1"));
    }
}

pub(super) fn write(index: &SearchIndex, name: &[u8], v: RespVersion, out: &mut Vec<u8>) {
    let modern = v == RespVersion::Resp3;
    let schema = index.schema();
    map(out, modern, 7);
    pair(out, b"index_name", name);
    simple(out, b"index_options");
    header(out, b'*', 0);
    simple(out, b"index_definition");
    map(out, modern, 4);
    pair(
        out,
        b"key_type",
        if schema.source == DocumentKind::Json {
            b"JSON"
        } else {
            b"HASH"
        },
    );
    simple(out, b"prefixes");
    header(out, b'*', schema.prefixes.len());
    for p in &schema.prefixes {
        simple(out, p);
    }
    simple(out, b"default_score");
    one(out, modern);
    pair(out, b"indexes_all", b"false");
    simple(out, b"attributes");
    header(out, b'*', schema.fields.len());
    for f in &schema.fields {
        let extra = match &f.kind {
            FieldKind::Text | FieldKind::Tag(_) => 1,
            FieldKind::Numeric => 0,
            FieldKind::Vector(v) => {
                4 + match v.algorithm {
                    Algorithm::Flat => 0,
                    Algorithm::Hnsw => 3 + if v.training.is_some() { 2 } else { 0 },
                    Algorithm::Vamana => 3 + usize::from(v.training.is_some()),
                }
            }
        };
        let flags = [
            (f.options.sortable, b"SORTABLE".as_slice()),
            (f.options.unnormalized, b"UNF"),
            (f.options.nostem, b"NOSTEM"),
            (f.options.noindex, b"NOINDEX"),
            (f.options.case_sensitive, b"CASESENSITIVE"),
        ]
        .into_iter()
        .filter_map(|(flag, name)| flag.then_some(name))
        .collect::<Vec<_>>();
        if modern {
            map(out, true, 4 + extra);
        } else {
            header(out, b'*', (3 + extra) * 2 + flags.len());
        }
        pair(out, b"identifier", &f.source);
        pair(out, b"attribute", &f.name);
        match &f.kind {
            FieldKind::Text => {
                pair(out, b"type", b"TEXT");
                simple(out, b"WEIGHT");
                let weight = super::query::score(f.options.weight);
                if modern {
                    out.push(b',');
                    out.extend_from_slice(weight.as_bytes());
                    out.extend_from_slice(b"\r\n");
                } else {
                    bulk(out, Some(weight.as_bytes()));
                }
            }
            FieldKind::Tag(sep) => {
                pair(out, b"type", b"TAG");
                pair(
                    out,
                    b"SEPARATOR",
                    if *sep == 0 {
                        b""
                    } else {
                        std::slice::from_ref(sep)
                    },
                );
            }
            FieldKind::Numeric => pair(out, b"type", b"NUMERIC"),
            FieldKind::Vector(v) => {
                pair(out, b"type", b"VECTOR");
                pair(
                    out,
                    b"algorithm",
                    match v.algorithm {
                        Algorithm::Flat => b"FLAT",
                        Algorithm::Hnsw => b"HNSW",
                        Algorithm::Vamana => b"SVS-VAMANA",
                    },
                );
                pair(
                    out,
                    b"data_type",
                    match v.precision {
                        Precision::Float32 => b"FLOAT32",
                        Precision::Float64 => b"FLOAT64",
                        Precision::Float16 => b"FLOAT16",
                        Precision::BFloat16 => b"BFLOAT16",
                        Precision::Int8 => b"INT8",
                        Precision::Uint8 => b"UINT8",
                    },
                );
                number(out, b"dim", v.dim);
                pair(
                    out,
                    b"distance_metric",
                    match v.metric {
                        Metric::Cosine => b"COSINE",
                        Metric::L2 => b"L2",
                        Metric::Ip => b"IP",
                    },
                );
                match v.algorithm {
                    Algorithm::Flat => {}
                    Algorithm::Hnsw => {
                        number(out, b"M", v.m);
                        number(out, b"ef_construction", v.ef_build);
                        number(out, b"ef_runtime", v.ef_search);
                        if v.training.is_some() {
                            pair(out, b"compression", b"SQ8");
                        }
                    }
                    Algorithm::Vamana => {
                        number(out, b"graph_max_degree", v.m);
                        number(out, b"construction_window_size", v.ef_build);
                        pair(
                            out,
                            b"compression",
                            if v.training.is_some() {
                                b"GlobalSQ8"
                            } else {
                                b"NO_COMPRESSION"
                            },
                        );
                    }
                }
                if let Some(n) = v.training {
                    number(out, b"training_threshold", n);
                }
            }
        }
        if modern {
            simple(out, b"flags");
            header(out, b'*', flags.len());
        }
        for flag in flags {
            simple(out, flag);
        }
    }
    number(out, b"num_docs", index.documents());
    number(out, b"indexing", 0);
    simple(out, b"percent_indexed");
    one(out, modern);
}
