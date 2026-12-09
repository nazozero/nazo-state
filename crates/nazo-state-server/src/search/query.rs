use super::{Cursor, header, invalid, parse_usize};
use crate::{
    engine::Engine,
    resp::{bulk, int},
    resp_codec::RespVersion,
};
use nazo_state::native::search::{
    DocumentKind, FieldKind, Knn, Schema, SearchIndex, SearchMatch, SearchValue,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(Default)]
struct Options<'a> {
    params: BTreeMap<&'a [u8], &'a [u8]>,
    fields: Option<Vec<(&'a [u8], &'a [u8])>>,
    skip: usize,
    limit: Option<usize>,
    sort: Option<(&'a [u8], bool)>,
    no_content: bool,
    with_scores: bool,
    scorer: Option<&'a [u8]>,
    dialect: Option<u8>,
    verbatim: bool,
    no_stopwords: bool,
    slop: Option<usize>,
    in_order: bool,
    in_fields: Option<Vec<&'a [u8]>>,
    keys: Option<BTreeSet<&'a [u8]>>,
}
fn options<'a>(c: &mut Cursor<'a>) -> io::Result<Options<'a>> {
    let mut opt = Options::default();
    while c.more() {
        if c.eat(b"VERBATIM") {
            opt.verbatim = true;
        } else if c.eat(b"NOSTOPWORDS") {
            opt.no_stopwords = true;
        } else if c.eat(b"INORDER") {
            opt.in_order = true;
        } else if c.eat(b"SLOP") {
            opt.slop = Some(c.number()?);
        } else if c.eat(b"INFIELDS") {
            let count = c.number()?;
            let end = c.end(count)?;
            let mut fields = Vec::new();
            while c.i < end {
                fields.push(c.get()?);
            }
            opt.in_fields = Some(fields);
        } else if c.eat(b"INKEYS") {
            let count = c.number()?;
            let end = c.end(count)?;
            let mut keys = BTreeSet::new();
            while c.i < end {
                keys.insert(c.get()?);
            }
            opt.keys = Some(keys);
        } else if c.eat(b"PARAMS") {
            let n = c.number()?;
            let end = c.end(n)?;
            if n % 2 != 0 {
                return Err(invalid("ERR invalid PARAMS count"));
            }
            while c.i < end {
                opt.params.insert(c.get()?, c.get()?);
            }
        } else if c.eat(b"RETURN") {
            let n = c.number()?;
            let end = c.end(n)?;
            let mut fields = Vec::new();
            let mut aliases = BTreeSet::new();
            while c.i < end {
                let src = c.get()?;
                let alias = if c.i < end && c.eat(b"AS") {
                    if c.i >= end {
                        return Err(invalid("ERR RETURN alias missing"));
                    }
                    c.get()?
                } else {
                    src
                };
                if aliases.insert(alias) {
                    fields.push((src, alias));
                }
            }
            if n == 0 {
                opt.no_content = true;
            }
            opt.fields = Some(fields);
        } else if c.eat(b"LIMIT") {
            opt.skip = c.number()?;
            opt.limit = Some(c.number()?);
        } else if c.eat(b"WITHSCORES") {
            opt.with_scores = true;
        } else if c.eat(b"SCORER") {
            let scorer = c.get()?;
            if ![
                b"BM25STD".as_slice(),
                b"DOCSCORE",
                b"BM25STD.NORM",
                b"BM25STD.TANH",
            ]
            .iter()
            .any(|s| scorer.eq_ignore_ascii_case(s))
            {
                return Err(invalid("ERR unsupported text scorer"));
            }
            opt.scorer = Some(scorer);
        } else if c.eat(b"NOCONTENT") {
            opt.no_content = true;
        } else if c.eat(b"SORTBY") {
            let src = c.get()?;
            let desc = c.eat(b"DESC");
            if !desc {
                c.eat(b"ASC");
            }
            opt.sort = Some((src, desc));
        } else if c.eat(b"DIALECT") {
            opt.dialect = Some(dialect(c)?);
        } else {
            return Err(invalid(format!(
                "SEARCH_ARG_UNRECOGNIZED Unknown argument `{}` at position {} for <main>",
                String::from_utf8_lossy(c.a.at(c.i)),
                c.i
            )));
        }
    }
    Ok(opt)
}
pub(super) fn dialect(c: &mut Cursor<'_>) -> io::Result<u8> {
    let raw = c
        .get()
        .map_err(|_| invalid("SEARCH_PARSE_ARGS Need an argument for DIALECT"))?;
    std::str::from_utf8(raw)
        .ok()
        .and_then(|s| s.parse::<u8>().ok())
        .filter(|d| (1..=4).contains(d))
        .ok_or_else(|| {
            invalid("SEARCH_PARSE_ARGS DIALECT requires a non negative integer >=1 and <= 4")
        })
}
type ParsedQuery<'a> = (Cow<'a, [u8]>, Option<Knn<'a>>, Vec<u8>);
pub(super) fn parse<'a>(
    expr: &'a [u8],
    params: &BTreeMap<&'a [u8], &'a [u8]>,
) -> io::Result<ParsedQuery<'a>> {
    if let Some(pos) = expr.windows(2).position(|s| s == b":[")
        && expr[pos + 2..]
            .get(..12)
            .is_some_and(|s| s.eq_ignore_ascii_case(b"VECTOR_RANGE"))
    {
        let field = expr[..pos]
            .trim_ascii()
            .strip_prefix(b"@")
            .ok_or_else(|| invalid("ERR missing vector range field"))?;
        let close = expr[pos + 2..]
            .iter()
            .position(|b| *b == b']')
            .ok_or_else(|| invalid("ERR incomplete vector range"))?
            + pos
            + 2;
        let mut words = expr[pos + 2..close]
            .split(u8::is_ascii_whitespace)
            .filter(|s| !s.is_empty());
        words.next();
        let resolve = |word: &'a [u8]| -> io::Result<&'a [u8]> {
            if let Some(name) = word.strip_prefix(b"$") {
                params
                    .get(name)
                    .copied()
                    .ok_or_else(|| invalid("ERR missing query parameter"))
            } else {
                Ok(word)
            }
        };
        let number = |word: &[u8]| -> io::Result<f64> {
            std::str::from_utf8(word)
                .ok()
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|n| n.is_finite() && *n >= 0.0)
                .ok_or_else(|| invalid("ERR invalid range value"))
        };
        let radius = number(resolve(
            words
                .next()
                .ok_or_else(|| invalid("ERR missing vector radius"))?,
        )?)?;
        let blob = resolve(
            words
                .next()
                .ok_or_else(|| invalid("ERR missing vector parameter"))?,
        )?;
        let mut epsilon = 0.01;
        if let Some(key) = words.next() {
            if !key.eq_ignore_ascii_case(b"EPSILON") {
                return Err(invalid("ERR unsupported vector range option"));
            }
            epsilon = number(resolve(
                words
                    .next()
                    .ok_or_else(|| invalid("ERR missing range epsilon"))?,
            )?)?;
            if words.next().is_some() {
                return Err(invalid("ERR excess vector range arguments"));
            }
        }
        let mut label = Vec::new();
        let tail = expr[close + 1..].trim_ascii();
        if !tail.is_empty() {
            let attr = tail
                .strip_prefix(b"=>{")
                .and_then(|s| s.strip_suffix(b"}"))
                .ok_or_else(|| invalid("ERR invalid range attributes"))?;
            for pair in attr.split(|b| *b == b';') {
                let Some(pos) = pair.iter().position(|b| *b == b':') else {
                    return Err(invalid("ERR invalid range attribute"));
                };
                let key = pair[..pos].trim_ascii();
                let value = pair[pos + 1..].trim_ascii();
                if key.eq_ignore_ascii_case(b"$YIELD_DISTANCE_AS") {
                    label = value.to_vec();
                } else if key.eq_ignore_ascii_case(b"$EPSILON") {
                    epsilon = number(resolve(value)?)?;
                } else {
                    return Err(invalid("ERR unknown range attribute"));
                }
            }
        }
        return Ok((
            Cow::Borrowed(b"*"),
            Some(Knn {
                field,
                blob,
                count: usize::MAX,
                ef: None,
                range: Some((radius, epsilon)),
            }),
            label,
        ));
    }
    let Some(at) = expr.windows(2).position(|s| s == b"=>") else {
        return Ok((parameters(expr, params)?, None, Vec::new()));
    };
    let filter = expr[..at].trim_ascii();
    let filter = filter
        .strip_prefix(b"(")
        .and_then(|s| s.strip_suffix(b")"))
        .unwrap_or(filter);
    let clause = expr[at + 2..]
        .trim_ascii()
        .strip_prefix(b"[")
        .and_then(|v| v.strip_suffix(b"]"))
        .ok_or_else(|| invalid("ERR invalid vector clause"))?;
    let mut words = clause
        .split(u8::is_ascii_whitespace)
        .filter(|s| !s.is_empty());
    let mut next = || {
        words
            .next()
            .ok_or_else(|| invalid("ERR invalid KNN expression"))
    };
    if !next()?.eq_ignore_ascii_case(b"KNN") {
        return Err(invalid("ERR unsupported vector clause"));
    }
    let n = next()?;
    let n = if let Some(p) = n.strip_prefix(b"$") {
        *params
            .get(p)
            .ok_or_else(|| invalid("ERR missing KNN count parameter"))?
    } else {
        n
    };
    let count = parse_usize(n)?;
    let field = next()?
        .strip_prefix(b"@")
        .ok_or_else(|| invalid("ERR missing vector field"))?;
    let parameter = next()?
        .strip_prefix(b"$")
        .ok_or_else(|| invalid("ERR missing vector parameter"))?;
    let blob = params
        .get(parameter)
        .ok_or_else(|| invalid("ERR missing vector parameter"))?;
    let mut label = [b"__".as_slice(), field, b"_score"].concat();
    let mut ef = None;
    while let Some(key) = words.next() {
        let value = words
            .next()
            .ok_or_else(|| invalid("ERR missing KNN option argument"))?;
        if key.eq_ignore_ascii_case(b"AS") {
            label = value.to_vec();
        } else if key.eq_ignore_ascii_case(b"EF_RUNTIME") {
            ef = Some(parse_usize(value)?);
        } else {
            return Err(invalid("ERR unsupported KNN option"));
        }
    }
    Ok((
        parameters(filter, params)?,
        Some(Knn {
            field,
            blob,
            count,
            ef,
            range: None,
        }),
        label,
    ))
}

/// Bind a parameter as one literal token. Escaping keeps spaces and query
/// operators in parameter values from becoming new parser structure.
pub(super) fn parameters<'a>(
    query: &'a [u8],
    params: &BTreeMap<&[u8], &[u8]>,
) -> io::Result<Cow<'a, [u8]>> {
    if !query.contains(&b'$') {
        return Ok(Cow::Borrowed(query));
    }
    let mut out = Vec::new();
    let mut at = 0;
    while at < query.len() {
        if query[at] == b'\\' && at + 1 < query.len() {
            out.extend_from_slice(&query[at..at + 2]);
            at += 2;
            continue;
        }
        if query[at] != b'$' {
            out.push(query[at]);
            at += 1;
            continue;
        }
        let start = at + 1;
        at = start;
        while query
            .get(at)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        {
            at += 1;
        }
        let name = &query[start..at];
        let value = params.get(name).ok_or_else(|| {
            invalid(format!(
                "SEARCH_PARAM_MISSING No such parameter `{}`",
                String::from_utf8_lossy(name)
            ))
        })?;
        for &byte in *value {
            if byte.is_ascii_whitespace() || byte.is_ascii_punctuation() && byte != b'_' {
                out.push(b'\\');
            }
            out.push(byte);
        }
    }
    Ok(Cow::Owned(out))
}

fn scoped_filter<'a>(filter: Cow<'a, [u8]>, fields: Option<&[&[u8]]>) -> Cow<'a, [u8]> {
    let Some(fields) = fields.filter(|fields| !fields.is_empty()) else {
        return filter;
    };
    let mut out = vec![b'@'];
    for (at, field) in fields.iter().enumerate() {
        if at != 0 {
            out.push(b'|');
        }
        for &byte in *field {
            if byte.is_ascii_whitespace() || byte.is_ascii_punctuation() && byte != b'_' {
                out.push(b'\\');
            }
            out.push(byte);
        }
    }
    out.extend_from_slice(b":(");
    out.extend_from_slice(&filter);
    out.push(b')');
    Cow::Owned(out)
}

fn native_options(
    opt: &Options<'_>,
    settings: &super::config::Settings,
) -> nazo_state::native::search::QueryOptions {
    let mut query = settings.query(opt.dialect);
    query.verbatim = opt.verbatim;
    query.no_stopwords = opt.no_stopwords;
    query.slop = opt.slop;
    query.in_order = opt.in_order;
    query
}

pub(super) fn parameter_dialect(expression: &[u8], dialect: u8) -> io::Result<()> {
    if dialect != 1 {
        return Ok(());
    }
    let mut escaped = false;
    for (offset, &byte) in expression.iter().enumerate() {
        if byte == b'$' && !escaped {
            let end = expression[offset + 1..]
                .iter()
                .position(|byte| !byte.is_ascii_alphanumeric() && *byte != b'_')
                .map_or(expression.len(), |length| offset + 1 + length);
            return Err(invalid(format!(
                "SEARCH_SYNTAX Syntax error at offset {offset} near {}",
                String::from_utf8_lossy(&expression[offset + 1..end])
            )));
        }
        escaped = !escaped && byte == b'\\';
    }
    Ok(())
}

pub(super) fn explain(
    index: &SearchIndex,
    mut c: Cursor<'_>,
    lines: bool,
    out: &mut Vec<u8>,
    settings: &super::config::Settings,
) -> io::Result<()> {
    use std::fmt::Write;
    let expression = c.get()?;
    let opt = options(&mut c)?;
    parameter_dialect(expression, native_options(&opt, settings).dialect)?;
    let (filter, vector, label) = parse(expression, &opt.params)?;
    let text = index.explain(&filter, native_options(&opt, settings))?;
    let text = if let Some(vector) = vector {
        let field = index
            .schema()
            .fields
            .iter()
            .find(|field| field.name == vector.field)
            .ok_or_else(|| invalid("ERR Unknown field"))?;
        let FieldKind::Vector(config) = field.kind else {
            return Err(invalid("ERR field is not a vector"));
        };
        if config.precision.decode(vector.blob, config.dim).is_none() {
            return Err(invalid("ERR invalid query vector blob size"));
        }
        let mut plan = String::from("VECTOR {\n");
        for line in text.lines() {
            writeln!(plan, "  {line}").unwrap();
        }
        if let Some((radius, epsilon)) = vector.range {
            writeln!(
                plan,
                "  RANGE @{} radius={} epsilon={}",
                String::from_utf8_lossy(vector.field),
                radius,
                epsilon
            )
            .unwrap();
        } else {
            writeln!(
                plan,
                "  KNN {} @{} AS {}",
                vector.count,
                String::from_utf8_lossy(vector.field),
                String::from_utf8_lossy(&label)
            )
            .unwrap();
        }
        plan.push_str("}\n");
        plan
    } else {
        text
    };
    if lines {
        header(out, b'*', text.split('\n').count());
        for line in text.split('\n') {
            out.push(b'+');
            out.extend(
                line.bytes()
                    .map(|byte| if byte == b'\r' { b' ' } else { byte }),
            );
            out.extend_from_slice(b"\r\n");
        }
    } else {
        bulk(out, Some(text.as_bytes()));
    }
    Ok(())
}

// RediSearch renders distances as twelve significant digits.
pub(super) fn score(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    if !value.is_finite() {
        return value.to_string();
    }
    if value.fract() == 0.0 && value >= i64::MIN as f64 && value < -(i64::MIN as f64) {
        return (value as i64).to_string();
    }
    let scientific = format!("{value:.11e}");
    let (mantissa, exp) = scientific.split_once('e').unwrap();
    let exponent: i32 = exp.parse().unwrap();
    if !(-4..12).contains(&exponent) {
        return format!(
            "{}e{exponent:+03}",
            mantissa.trim_end_matches('0').trim_end_matches('.')
        );
    }
    let digits = (11 - exponent).max(0) as usize;
    let fixed = format!("{value:.digits$}");
    if fixed.contains('.') {
        fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        fixed
    }
}
fn field_value<'a>(
    doc: &'a SearchMatch<'_>,
    schema: &Schema,
    name: &[u8],
) -> io::Result<Option<Cow<'a, [u8]>>> {
    let Some(value) = doc.project_value(schema, name)? else {
        return Ok(None);
    };
    let value = match value {
        SearchValue::Number(value) => Cow::Owned(score(value).into_bytes()),
        SearchValue::Bytes(value)
            if schema
                .fields
                .iter()
                .any(|f| f.name == name && matches!(f.kind, FieldKind::Numeric)) =>
        {
            let number = std::str::from_utf8(&value)
                .ok()
                .and_then(|s| s.parse::<f64>().ok())
                .ok_or_else(|| invalid("SEARCH_NUMERIC_VALUE_INVALID Invalid numeric value"))?;
            Cow::Owned(score(number).into_bytes())
        }
        SearchValue::Bytes(value) => value,
    };
    Ok(Some(value))
}

pub(super) fn sortable_value(schema: &Schema, name: &[u8]) -> bool {
    schema.fields.iter().any(|f| {
        f.name == name
            && f.options.sortable
            && (f.options.unnormalized
                || schema.source == DocumentKind::Json
                || matches!(f.kind, FieldKind::Numeric))
    })
}

fn returned_value<'a>(
    indexed: &'a SearchMatch<'_>,
    current: &'a SearchMatch<'_>,
    schema: &Schema,
    source: &[u8],
) -> io::Result<Option<Cow<'a, [u8]>>> {
    field_value(
        if sortable_value(schema, source) {
            indexed
        } else {
            current
        },
        schema,
        source,
    )
}

fn emit_fields(
    out: &mut Vec<u8>,
    v: RespVersion,
    doc: &SearchMatch<'_>,
    indexed: &SearchMatch<'_>,
    schema: &Schema,
    label: &[u8],
    opt: &Options<'_>,
) -> io::Result<()> {
    let mut values = Vec::new();
    if let Some(fields) = &opt.fields {
        // The vector pipeline registers its computed result before document
        // loaders. RETURN selects that existing output name; AS creates a
        // document lookup rather than an alias of the computed distance.
        if fields.iter().any(|(_, alias)| *alias == label)
            && let Some(distance) = doc.distance
        {
            values.push((label, Cow::Owned(score(distance).into_bytes())));
        }
        // SORTBY registers its lookup column before RETURN. Available sorting
        // values keep that column's source; a normalized text value still has
        // to be loaded using the explicitly requested document path.
        if let Some((by, _)) = opt.sort
            && by != label
            && let Some(&(source, _)) = fields.iter().find(|(_, alias)| *alias == by)
        {
            let retained = sortable_value(schema, by)
                || schema
                    .fields
                    .iter()
                    .any(|f| f.name == by && !f.options.sortable);
            if let Some(value) =
                returned_value(indexed, doc, schema, if retained { by } else { source })?
            {
                values.push((by, value));
            }
        }
        for &(source, alias) in fields {
            if (alias == label && doc.distance.is_some())
                || opt.sort.is_some_and(|(by, _)| by == alias && by != label)
            {
                continue;
            }
            if let Some(value) = returned_value(indexed, doc, schema, source)? {
                values.push((alias, value));
            }
        }
    } else {
        if !label.is_empty()
            && let Some(n) = doc.distance
        {
            values.push((label, Cow::Owned(score(n).into_bytes())));
        }
        if let Some((by, _)) = opt.sort
            && by != label
            && let Some(value) = returned_value(indexed, doc, schema, by)?
        {
            values.push((by, value));
        }
        for (key, value) in doc.content_fields()? {
            // LOAD * retains the lookup slot's position but returns the raw
            // hash value, including its original numeric spelling.
            if let Some((_, prior)) = values.iter_mut().find(|(name, _)| *name == key) {
                *prior = Cow::Borrowed(value);
            } else {
                values.push((key, Cow::Borrowed(value)));
            }
        }
    }
    if v == RespVersion::Resp3 {
        out.extend_from_slice(b"+extra_attributes\r\n");
        header(out, b'%', values.len());
    } else {
        header(out, b'*', values.len() * 2);
    }
    for (k, data) in values {
        if out.len().saturating_add(k.len()).saturating_add(data.len()) > crate::limits::MAX_FRAME {
            return Err(invalid("ERR search reply exceeds service limit"));
        }
        bulk(out, Some(k));
        bulk(out, Some(&data));
    }
    Ok(())
}

pub(super) fn apply_scorer(
    results: &mut [SearchMatch<'_>],
    scorer: Option<&[u8]>,
    settings: &super::config::Settings,
) -> io::Result<()> {
    let Some(scorer) = scorer else { return Ok(()) };
    if ![
        b"BM25STD".as_slice(),
        b"DOCSCORE",
        b"BM25STD.NORM",
        b"BM25STD.TANH",
    ]
    .iter()
    .any(|s| scorer.eq_ignore_ascii_case(s))
    {
        return Err(invalid("ERR unsupported text scorer"));
    }
    let max = results.iter().map(|h| h.score).fold(0., f64::max);
    for hit in results {
        if scorer.eq_ignore_ascii_case(b"DOCSCORE") {
            hit.score = 1.;
        } else if scorer.eq_ignore_ascii_case(b"BM25STD.NORM") {
            hit.score = if max == 0. { 0. } else { hit.score / max };
        } else if scorer.eq_ignore_ascii_case(b"BM25STD.TANH") {
            hit.score = (hit.score / settings.tanh_factor as f64).tanh();
        }
    }
    Ok(())
}
pub(super) fn execute(
    db: &impl Engine,
    id: nazo_state::DatabaseId,
    index: &mut SearchIndex,
    c: Cursor<'_>,
    v: RespVersion,
    out: &mut Vec<u8>,
    settings: &super::config::Settings,
) -> io::Result<()> {
    execute_profile(db, id, index, c, v, out, settings, None)
}
#[allow(clippy::too_many_arguments)]
pub(super) fn execute_profile(
    db: &impl Engine,
    id: nazo_state::DatabaseId,
    index: &mut SearchIndex,
    mut c: Cursor<'_>,
    v: RespVersion,
    out: &mut Vec<u8>,
    settings: &super::config::Settings,
    mut profile: Option<&mut super::profile::Trace>,
) -> io::Result<()> {
    let expression = c.get()?;
    let opt = options(&mut c)?;
    settings.limit(opt.skip, opt.limit.unwrap_or(0), false)?;
    parameter_dialect(expression, native_options(&opt, settings).dialect)?;
    let (filter, knn, label) = parse(expression, &opt.params)?;
    let filter = scoped_filter(filter, opt.in_fields.as_deref());
    let schema = index.schema();
    if let Some((by, _)) = opt.sort
        && by != label
        && !schema.fields.iter().any(|field| field.name == by)
    {
        return Err(invalid(format!(
            "SEARCH_PROP_NOT_FOUND Property `{}` not loaded nor in schema",
            String::from_utf8_lossy(by)
        )));
    }
    let vector_order = knn.is_some();
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Parse arguments", 0);
    }
    let report = index.query_with_report(&filter, knn, native_options(&opt, settings))?;
    if let Some(trace) = profile.as_deref_mut() {
        trace.index(report.postings_read, report.prefix_expansions_limited);
    }
    let prefix_expansions_limited = report.prefix_expansions_limited;
    let mut results = report.matches;
    if let Some(keys) = &opt.keys {
        results.retain(|hit| keys.contains(hit.name));
    }
    apply_scorer(&mut results, opt.scorer.or(Some(settings.scorer)), settings)?;
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Filter and score", results.len());
    }
    if !vector_order && opt.sort.is_none() {
        results.sort_by(|a, b| b.score.total_cmp(&a.score));
    }
    if let Some((by, desc)) = opt.sort {
        if by == label && !label.is_empty() {
            if desc {
                results.reverse();
            }
        } else {
            let numeric = schema.fields.iter().any(|f| {
                f.name == by && matches!(f.kind, nazo_state::native::search::FieldKind::Numeric)
            });
            let mut keyed = results
                .into_iter()
                .map(|doc| {
                    let field = doc.project(schema, by)?.map(Cow::into_owned);
                    Ok((field, doc))
                })
                .collect::<io::Result<Vec<_>>>()?;
            keyed.sort_by(|(a, _), (b, _)| {
                let cmp = if numeric {
                    let num = |v: &Option<Vec<u8>>| {
                        v.as_deref()
                            .and_then(|x| std::str::from_utf8(x).ok())
                            .and_then(|x| x.parse::<f64>().ok())
                            .unwrap_or(f64::INFINITY)
                    };
                    num(a).total_cmp(&num(b))
                } else {
                    a.cmp(b)
                };
                if desc { cmp.reverse() } else { cmp }
            });
            results = keyed.into_iter().map(|(_, doc)| doc).collect();
        }
    }
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Sort", results.len());
    }
    let mut loaded = Vec::with_capacity(results.len());
    for hit in results {
        let fields = if opt.no_content {
            None
        } else {
            let Some(fields) = super::loader::load(db, id, schema.source, &hit)? else {
                continue;
            };
            Some(fields)
        };
        loaded.push((hit, fields));
    }
    let total = loaded.len();
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Load", total);
    }
    let hits = loaded
        .into_iter()
        .take(settings.max_search)
        .skip(opt.skip)
        .take(opt.limit.unwrap_or(10));
    let count = hits.len();
    let modern = v == RespVersion::Resp3;
    if modern {
        out.extend_from_slice(b"%5\r\n+attributes\r\n*0\r\n+format\r\n+STRING\r\n+results\r\n");
        header(out, b'*', count);
    } else {
        header(
            out,
            b'*',
            1 + count * ((if opt.no_content { 1 } else { 2 }) + usize::from(opt.with_scores)),
        );
        int(out, total as i64);
    }
    for (hit, fields) in hits {
        if modern {
            header(
                out,
                b'%',
                (if opt.no_content { 2 } else { 3 }) + usize::from(opt.with_scores),
            );
            out.extend_from_slice(b"+id\r\n");
        }
        if out.len().saturating_add(hit.name.len()) > crate::limits::MAX_FRAME {
            return Err(invalid("ERR search reply exceeds service limit"));
        }
        bulk(out, Some(hit.name));
        if opt.with_scores {
            let score = if hit.score.is_nan() {
                "nan".to_owned()
            } else {
                hit.score.to_string()
            };
            if modern {
                out.extend_from_slice(b"+score\r\n,");
                out.extend_from_slice(score.as_bytes());
                out.extend_from_slice(b"\r\n");
            } else {
                bulk(out, Some(score.as_bytes()));
            }
        }
        if !opt.no_content {
            emit_fields(
                out,
                v,
                &hit.with_fields(fields.as_ref().unwrap()),
                &hit,
                schema,
                &label,
                &opt,
            )?;
        }
        if modern {
            out.extend_from_slice(b"+values\r\n*0\r\n");
        }
    }
    if modern {
        out.extend_from_slice(b"+total_results\r\n");
        int(out, total as i64);
        out.extend_from_slice(b"+warning\r\n");
        emit_warnings(out, prefix_expansions_limited);
    }
    if let Some(trace) = profile {
        trace.mark("Serialize", count);
    }
    Ok(())
}

pub(super) fn emit_warnings(out: &mut Vec<u8>, prefix_expansions_limited: bool) {
    if prefix_expansions_limited {
        out.extend_from_slice(b"*1\r\n+Max prefix expansions limit was reached\r\n");
    } else {
        out.extend_from_slice(b"*0\r\n");
    }
}
