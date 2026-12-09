use super::{Cursor, invalid};
use nazo_state::native::search::{
    Algorithm, DocumentKind, Field, FieldKind, Metric, Precision, Schema, VectorField,
};
use std::io;

pub(super) fn parse(mut c: Cursor<'_>) -> io::Result<Schema> {
    let mut source = DocumentKind::Hash;
    let mut prefixes = vec![Vec::new()];
    while !c.eat(b"SCHEMA") {
        if c.eat(b"ON") {
            source = if c.eat(b"HASH") {
                DocumentKind::Hash
            } else if c.eat(b"JSON") {
                DocumentKind::Json
            } else {
                return Err(invalid("ERR invalid index type"));
            };
        } else if c.eat(b"PREFIX") {
            let n = c.number()?;
            c.end(n)?;
            prefixes = (0..n)
                .map(|_| c.get().map(<[u8]>::to_vec))
                .collect::<io::Result<_>>()?;
        } else {
            return Err(invalid(
                "ERR unsupported FT.CREATE option or missing SCHEMA",
            ));
        }
    }
    let mut schema = Schema {
        source,
        prefixes,
        fields: Vec::new(),
    };
    fields(&mut c, &mut schema)?;
    Ok(schema)
}
pub(super) fn fields(c: &mut Cursor<'_>, schema: &mut Schema) -> io::Result<()> {
    let source = schema.source;
    if !c.more() {
        return Err(invalid("ERR missing schema fields"));
    }
    while c.more() {
        let src = c.get()?;
        let alias = if c.eat(b"AS") { c.get()? } else { src };
        let kind = if c.eat(b"TEXT") {
            FieldKind::Text
        } else if c.eat(b"NUMERIC") {
            FieldKind::Numeric
        } else if c.eat(b"TAG") {
            let sep = if c.eat(b"SEPARATOR") {
                let s = c.get()?;
                if s.len() != 1 {
                    return Err(invalid("ERR invalid TAG separator"));
                }
                s[0]
            } else if source == DocumentKind::Hash {
                b','
            } else {
                0
            };
            FieldKind::Tag(sep)
        } else if c.eat(b"VECTOR") {
            FieldKind::Vector(vector(c)?)
        } else {
            return Err(invalid("ERR unsupported search field type"));
        };
        if schema.fields.iter().any(|f| f.name == alias) {
            return Err(invalid(format!(
                "SEARCH_QUERY_BAD Duplicate field in schema - {}",
                String::from_utf8_lossy(alias)
            )));
        }
        schema.fields.push(Field {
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

fn vector(c: &mut Cursor<'_>) -> io::Result<VectorField> {
    let algorithm = if c.eat(b"FLAT") {
        Algorithm::Flat
    } else if c.eat(b"HNSW") {
        Algorithm::Hnsw
    } else {
        return Err(invalid("ERR unsupported vector index algorithm"));
    };
    let n = c.number()?;
    let end = c.end(n)?;
    if n % 2 != 0 {
        return Err(invalid("ERR invalid vector parameter count"));
    }
    let (mut precision, mut dim, mut metric) = (None, None, None);
    let (mut m, mut ef_build, mut ef_search) = (16, 200, 10);
    while c.i < end {
        if c.eat(b"TYPE") {
            precision = Some(if c.eat(b"FLOAT32") {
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
            });
        } else if c.eat(b"DISTANCE_METRIC") {
            metric = Some(if c.eat(b"L2") {
                Metric::L2
            } else if c.eat(b"IP") {
                Metric::Ip
            } else if c.eat(b"COSINE") {
                Metric::Cosine
            } else {
                return Err(invalid("ERR invalid vector metric"));
            });
        } else if c.eat(b"DIM") {
            dim = Some(c.number()?);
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
    Ok(VectorField {
        algorithm,
        dim: dim.ok_or_else(|| invalid("ERR vector DIM required"))?,
        metric: metric.ok_or_else(|| invalid("ERR vector DISTANCE_METRIC required"))?,
        precision: precision.ok_or_else(|| invalid("ERR vector TYPE required"))?,
        m,
        ef_build,
        ef_search,
    })
}
