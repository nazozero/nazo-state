//! Text/vector fusion over one immutable Search index snapshot.
use super::{
    Cursor, aggregate,
    aggregate::{Seed, Step},
    expression::{Emit, Value},
    header, invalid, query,
};
use crate::{resp, resp_codec::RespVersion};
use nazo_state::native::search::{Algorithm, FieldKind, Knn, Metric, SearchIndex, SearchMatch};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io,
    time::Instant,
};

const DIALECT_ERROR: &str = "SEARCH_PARSE_ARGS DIALECT is not supported in FT.HYBRID or any of its subqueries. Please check the documentation on search-default-dialect configuration.";

enum Fusion {
    Rrf(f64),
    Linear(f64, f64),
}
struct Options<'a> {
    text: &'a [u8],
    scorer: Option<&'a [u8]>,
    text_alias: Option<&'a [u8]>,
    field: &'a [u8],
    parameter: &'a [u8],
    count: usize,
    ef: Option<usize>,
    radius: Option<f64>,
    epsilon: Option<f64>,
    rerank: bool,
    filter: &'a [u8],
    vector_alias: Option<&'a [u8]>,
    fusion: Fusion,
    window: usize,
    score_alias: Option<&'a [u8]>,
    no_sort: bool,
    expand: bool,
    timeout: Option<usize>,
}
fn display(raw: &[u8]) -> Cow<'_, str> {
    String::from_utf8_lossy(raw)
}
fn integer(raw: &[u8]) -> Option<usize> {
    std::str::from_utf8(raw).ok()?.parse().ok()
}
fn number(raw: &[u8]) -> Option<f64> {
    let n: f64 = std::str::from_utf8(raw).ok()?.parse().ok()?;
    (!n.is_nan()).then_some(n)
}
fn argument<'a>(c: &mut Cursor<'a>, name: &str) -> io::Result<&'a [u8]> {
    c.get().map_err(|_| {
        invalid(format!(
            "SEARCH_PARSE_ARGS Missing argument value for {name}"
        ))
    })
}
fn positive(c: &mut Cursor<'_>, name: &str) -> io::Result<usize> {
    integer(argument(c, name)?)
        .filter(|n| *n > 0 && *n <= i64::MAX as usize)
        .ok_or_else(|| invalid(format!("SEARCH_SYNTAX Invalid {name} value")))
}
fn counted(c: &mut Cursor<'_>) -> io::Result<usize> {
    let raw = c
        .get()
        .map_err(|_| invalid("SEARCH_PARSE_ARGS Missing argument count"))?;
    let n = integer(raw)
        .filter(|n| *n <= u32::MAX as usize)
        .ok_or_else(|| {
            invalid("SEARCH_PARSE_ARGS Invalid argument count: expected an unsigned integer")
        })?;
    if n == 0 || n % 2 != 0 {
        return Err(invalid(format!(
            "SEARCH_SYNTAX Invalid argument count: {n} (must be a positive even number for key/value pairs)"
        )));
    }
    c.i.checked_add(n)
        .ok_or_else(|| invalid("SEARCH_SYNTAX Invalid argument count"))
}
fn unique(seen: &mut BTreeSet<Vec<u8>>, raw: &[u8]) -> io::Result<()> {
    if seen.insert(raw.to_ascii_uppercase()) {
        Ok(())
    } else {
        Err(invalid(format!(
            "SEARCH_PARAM_DUP Duplicate {} argument",
            display(raw)
        )))
    }
}
fn parse_prefix<'a>(c: &mut Cursor<'a>) -> io::Result<Options<'a>> {
    if c.a.get(c.i).and_then(integer).is_some_and(|n| n > 0) {
        if integer(c.get()?) != Some(2) {
            return Err(invalid(
                "SEARCH_PARSE_ARGS FT.HYBRID currently supports only two subqueries",
            ));
        }
        if !c.eat(b"SEARCH") {
            return Err(invalid("SEARCH_SYNTAX SEARCH keyword is required"));
        }
    } else if !c.eat(b"SEARCH") {
        return Err(invalid(
            "SEARCH_SYNTAX Invalid subqueries count: expected an unsigned integer",
        ));
    }
    let text = c
        .get()
        .map_err(|_| invalid("SEARCH_PARSE_ARGS No query string provided for SEARCH"))?;
    let mut scorer = None;
    let mut text_alias = None;
    while c.more() && !c.a.at(c.i).eq_ignore_ascii_case(b"VSIM") {
        if c.eat(b"SCORER") {
            scorer = Some(argument(c, "SCORER")?);
        } else if c.eat(b"YIELD_SCORE_AS") {
            text_alias = Some(argument(c, "YIELD_SCORE_AS")?);
        } else if c.eat(b"DIALECT") {
            return Err(invalid(DIALECT_ERROR));
        } else {
            return Err(invalid(format!(
                "SEARCH_ARG_UNRECOGNIZED Unknown argument `{}` in SEARCH",
                display(c.get()?)
            )));
        }
    }
    if !c.eat(b"VSIM") {
        return Err(invalid("SEARCH_SYNTAX VSIM argument is required"));
    }
    let field = c
        .get()
        .map_err(|_| invalid("SEARCH_SYNTAX Missing vector field name"))?
        .strip_prefix(b"@")
        .ok_or_else(|| invalid("SEARCH_SYNTAX Missing @ prefix for vector field name"))?;
    let parameter = c
        .get()
        .map_err(|_| invalid("SEARCH_SYNTAX Missing vector argument"))?
        .strip_prefix(b"$")
        .ok_or_else(|| {
            invalid(
                "SEARCH_SYNTAX Invalid vector argument, expected a parameter name starting with $",
            )
        })?;
    let mut opt = Options {
        text,
        scorer,
        text_alias,
        field,
        parameter,
        count: 10,
        ef: None,
        radius: None,
        epsilon: None,
        rerank: false,
        filter: b"*",
        vector_alias: None,
        fusion: Fusion::Rrf(60.),
        window: 20,
        score_alias: None,
        no_sort: false,
        expand: false,
        timeout: None,
    };
    let method = if c.eat(b"KNN") {
        Some(false)
    } else if c.eat(b"RANGE") {
        Some(true)
    } else {
        None
    };
    if let Some(range) = method {
        let start = c.i + 1;
        let end = counted(c)?;
        let mut seen = BTreeSet::new();
        while c.i < end {
            if !c.more() {
                let provided = c.i - start;
                return Err(invalid(format!(
                    "SEARCH_SYNTAX Expected arguments {}, but {} {} provided",
                    end - start,
                    provided,
                    if provided == 1 { "was" } else { "were" }
                )));
            }
            let key = c.get()?;
            unique(&mut seen, key)?;
            if !range && key.eq_ignore_ascii_case(b"K") {
                opt.count = positive(c, "K")?;
            } else if !range && key.eq_ignore_ascii_case(b"EF_RUNTIME") {
                opt.ef = Some(positive(c, "EF_RUNTIME")?);
            } else if key.eq_ignore_ascii_case(b"RERANK") {
                argument(c, "RERANK")?;
                opt.rerank = true;
            } else if range && key.eq_ignore_ascii_case(b"RADIUS") {
                opt.radius = Some(
                    number(argument(c, "RADIUS")?)
                        .filter(|n| *n >= 0.)
                        .ok_or_else(|| invalid("SEARCH_SYNTAX Invalid RADIUS value"))?,
                );
            } else if range && key.eq_ignore_ascii_case(b"EPSILON") {
                opt.epsilon = Some(
                    number(argument(c, "EPSILON")?)
                        .filter(|n| *n > 0.)
                        .ok_or_else(|| invalid("SEARCH_SYNTAX Invalid EPSILON value"))?,
                );
            } else if !range && key.eq_ignore_ascii_case(b"SHARD_K_RATIO") {
                number(argument(c, "SHARD_K_RATIO")?)
                    .filter(|n| *n > 0. && *n <= 1.)
                    .ok_or_else(|| invalid("SEARCH_SYNTAX Invalid SHARD_K_RATIO value"))?;
            } else {
                return Err(invalid(format!(
                    "SEARCH_ARG_UNRECOGNIZED Unknown argument `{}` in {}",
                    display(key),
                    if range { "RANGE" } else { "KNN" }
                )));
            }
        }
        let required = if range { b"RADIUS".as_slice() } else { b"K" };
        if !seen.contains(required) {
            return Err(invalid(format!(
                "SEARCH_PARSE_ARGS Missing required argument {}",
                display(required)
            )));
        }
    }
    if c.eat(b"FILTER") {
        let raw = c
            .get()
            .map_err(|_| invalid("SEARCH_PARSE_ARGS Missing argument count for FILTER"))?;
        if let Some(count) = integer(raw) {
            let end = c.end(count).map_err(|_| invalid(format!("SEARCH_SYNTAX Not enough arguments in FILTER, specified {count} but provided only {}", c.a.len() - c.i)))?;
            if count == 0 {
                return Err(invalid(
                    "SEARCH_PARSE_ARGS Missing filter-expression for FILTER",
                ));
            }
            opt.filter = c.get()?;
            let mut seen = BTreeSet::new();
            while c.i < end {
                let key = c.get()?;
                unique(&mut seen, key)?;
                if key.eq_ignore_ascii_case(b"POLICY") {
                    let policy = argument(c, "POLICY")?;
                    if !policy.eq_ignore_ascii_case(b"ADHOC")
                        && !policy.eq_ignore_ascii_case(b"BATCHES")
                    {
                        return Err(invalid("SEARCH_PARSE_ARGS POLICY: Invalid value"));
                    }
                } else if key.eq_ignore_ascii_case(b"BATCH_SIZE") {
                    positive(c, "BATCH_SIZE")?;
                } else {
                    return Err(invalid(format!(
                        "SEARCH_PARSE_ARGS {}: Unknown argument",
                        display(key)
                    )));
                }
                if c.i > end {
                    return Err(invalid(
                        "SEARCH_PARSE_ARGS Missing argument value for FILTER",
                    ));
                }
            }
        } else {
            opt.filter = raw;
        }
    }
    while c.eat(b"YIELD_SCORE_AS") {
        if opt.vector_alias.is_some() {
            return Err(invalid(
                "SEARCH_PARAM_DUP Duplicate YIELD_SCORE_AS argument",
            ));
        }
        opt.vector_alias = Some(argument(c, "YIELD_SCORE_AS")?);
    }
    Ok(opt)
}
fn combine<'a>(c: &mut Cursor<'a>, opt: &mut Options<'a>) -> io::Result<()> {
    let method = argument(c, "COMBINE")?;
    let linear = if method.eq_ignore_ascii_case(b"LINEAR") {
        true
    } else if method.eq_ignore_ascii_case(b"RRF") {
        false
    } else {
        return Err(invalid(format!(
            "SEARCH_SYNTAX Unknown COMBINE method `{}`",
            display(method)
        )));
    };
    let name = if linear { "LINEAR" } else { "RRF" };
    let raw = c
        .get()
        .map_err(|_| invalid(format!("SEARCH_PARSE_ARGS Missing {name} argument count")))?;
    let count = integer(raw).filter(|n| *n <= u32::MAX as usize)
        .ok_or_else(|| invalid(format!("SEARCH_PARSE_ARGS Invalid {name} argument count, error: Could not convert argument to expected type")))?;
    if count % 2 != 0 {
        return Err(invalid(format!(
            "SEARCH_PARSE_ARGS {name} expects pairs of key value arguments, argument count must be an even number"
        )));
    }
    let end = c.end(count).map_err(|_| {
        invalid(format!(
            "SEARCH_SYNTAX Not enough arguments in {name}, specified {count} but provided only {}",
            c.a.len() - c.i
        ))
    })?;
    let (mut alpha, mut beta, mut constant) = (None, None, 60.);
    let mut seen = BTreeSet::new();
    while c.i < end {
        let key = c.get()?;
        if !seen.insert(key.to_ascii_uppercase()) {
            return Err(invalid(format!(
                "SEARCH_PARSE_ARGS {}: Argument was specified more than once",
                display(key)
            )));
        }
        let value = c.get()?;
        if key.eq_ignore_ascii_case(b"YIELD_SCORE_AS") {
            opt.score_alias = Some(value);
        } else if key.eq_ignore_ascii_case(b"WINDOW") {
            opt.window = integer(value)
                .filter(|n| *n > 0 && *n <= i64::MAX as usize)
                .ok_or_else(|| invalid("SEARCH_PARSE_ARGS WINDOW: Value is out of range"))?;
        } else if linear
            && (key.eq_ignore_ascii_case(b"ALPHA") || key.eq_ignore_ascii_case(b"BETA"))
            || !linear && key.eq_ignore_ascii_case(b"CONSTANT")
        {
            let n = number(value).ok_or_else(|| {
                invalid(format!(
                    "SEARCH_PARSE_ARGS {}: Could not convert argument to expected type",
                    display(key)
                ))
            })?;
            if key.eq_ignore_ascii_case(b"ALPHA") {
                alpha = Some(n);
            } else if key.eq_ignore_ascii_case(b"BETA") {
                beta = Some(n);
            } else {
                constant = n;
            }
        } else {
            return Err(invalid(format!(
                "SEARCH_PARSE_ARGS {}: Unknown argument",
                display(key)
            )));
        }
    }
    if linear && alpha.is_some() != beta.is_some() {
        return Err(invalid(format!(
            "SEARCH_SYNTAX Missing value for {}",
            if alpha.is_some() { "BETA" } else { "ALPHA" }
        )));
    }
    opt.fusion = if linear {
        Fusion::Linear(alpha.unwrap_or(0.3), beta.unwrap_or(0.7))
    } else {
        Fusion::Rrf(constant)
    };
    if c.eat(b"YIELD_SCORE_AS") {
        if opt.score_alias.is_some() {
            return Err(invalid(
                "SEARCH_PARSE_ARGS YIELD_SCORE_AS specified more than once",
            ));
        }
        opt.score_alias = Some(argument(c, "YIELD_SCORE_AS")?);
    }
    Ok(())
}
struct Ranked<'a> {
    hit: SearchMatch<'a>,
    text: Option<(usize, f64)>,
    vector: Option<(usize, f64)>,
}
fn similarity(metric: Metric, distance: f64) -> f64 {
    match metric {
        Metric::L2 => 1. / (1. + distance),
        Metric::Cosine => (1. + (1. - distance)) / 2.,
        // Redis 8.12 applies its IP normalizer to the returned distance.
        Metric::Ip => (1. + distance) / 2.,
    }
}
#[allow(clippy::too_many_arguments)]
pub(super) fn execute_profile(
    db: &impl crate::engine::Engine,
    id: nazo_state::DatabaseId,
    index: &SearchIndex,
    c: Cursor<'_>,
    version: RespVersion,
    out: &mut Vec<u8>,
    settings: &super::config::Settings,
    profile: Option<&mut super::profile::Trace>,
) -> io::Result<()> {
    execute_with_budget(
        db,
        id,
        index,
        c,
        version,
        out,
        settings,
        profile,
        &mut crate::commands::NativeExecution {
            budget: crate::commands::ExecutionBudget::Service,
            sink: None,
        },
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn execute_with_budget(
    db: &impl crate::engine::Engine,
    id: nazo_state::DatabaseId,
    index: &SearchIndex,
    mut c: Cursor<'_>,
    version: RespVersion,
    out: &mut Vec<u8>,
    settings: &super::config::Settings,
    mut profile: Option<&mut super::profile::Trace>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    let started = Instant::now();
    let mut opt = parse_prefix(&mut c)?;
    let mut seen = BTreeSet::new();
    let (mut steps, params, page, _) = aggregate::parse_with(
        &mut c,
        |c| {
            let key = c.a.at(c.i);
            if [
                b"COMBINE".as_slice(),
                b"NOSORT",
                b"TIMEOUT",
                b"FORMAT",
                b"LIMIT",
                b"SORTBY",
                b"PARAMS",
                b"GROUPBY",
                b"FILTER",
            ]
            .iter()
            .any(|v| key.eq_ignore_ascii_case(v))
                && !seen.insert(key.to_ascii_uppercase())
            {
                return Err(invalid(format!(
                    "SEARCH_PARSE_ARGS {}: Argument was specified more than once",
                    display(key)
                )));
            }
            if c.eat(b"COMBINE") {
                combine(c, &mut opt)?;
            } else if c.eat(b"NOSORT") {
                opt.no_sort = true;
            } else if c.eat(b"FORMAT") {
                let raw = argument(c, "FORMAT")?;
                opt.expand = raw.eq_ignore_ascii_case(b"EXPAND");
                if !opt.expand && !raw.eq_ignore_ascii_case(b"STRING") {
                    return Err(invalid("SEARCH_PARSE_ARGS FORMAT: Invalid value"));
                }
            } else if c.eat(b"TIMEOUT") {
                opt.timeout = Some(integer(argument(c, "TIMEOUT")?).ok_or_else(|| {
                    invalid(
                        "SEARCH_PARSE_ARGS TIMEOUT: Could not convert argument to expected type",
                    )
                })?);
            } else if c.eat(b"DIALECT") {
                return Err(invalid(DIALECT_ERROR));
            } else if c.eat(b"WITHCURSOR") || c.eat(b"WITHSCORES") {
                return Err(invalid(format!(
                    "SEARCH_PARSE_ARGS {}: Unknown argument",
                    display(key)
                )));
            } else if c.eat(b"EXPLAINSCORE") {
                return Err(invalid("ERR FT.HYBRID score explanations are unavailable"));
            } else {
                if key.eq_ignore_ascii_case(b"LOAD")
                    && c.a.get(c.i + 1).and_then(integer) == Some(0)
                {
                    return Err(invalid(
                        "SEARCH_PARSE_ARGS Bad arguments for LOAD: Expected number of fields or `*`",
                    ));
                }
                if key.eq_ignore_ascii_case(b"GROUPBY")
                    && c.a.get(c.i + 1).and_then(integer) == Some(0)
                {
                    return Err(invalid(
                        "SEARCH_PARSE_ARGS Bad arguments for GROUPBY: Expected at least one property",
                    ));
                }
                return Ok(false);
            }
            Ok(true)
        },
        settings,
    )?;
    if opt.no_sort && steps.iter().any(|s| matches!(s, Step::Sort(..))) {
        return Err(invalid(
            "SEARCH_PARSE_ARGS NOSORT is not allowed with SORTBY",
        ));
    }
    for step in &steps {
        if let Step::Limit(offset, count) = *step {
            if count == 0 && offset != 0 {
                return Err(invalid(
                    "SEARCH_LIMIT The `offset` of the LIMIT must be 0 when `num` is 0",
                ));
            }
            if offset
                .checked_add(count)
                .is_none_or(|sum| sum > i64::MAX as usize)
            {
                return Err(invalid("SEARCH_PARSE_ARGS LIMIT offset + count overflow"));
            }
        }
    }
    let blob = params.get(opt.parameter).copied().ok_or_else(|| {
        invalid(format!(
            "SEARCH_PARAM_MISSING No such parameter `{}`",
            display(opt.parameter)
        ))
    })?;
    let vector = index
        .schema()
        .fields
        .iter()
        .find(|f| f.name == opt.field)
        .and_then(|f| {
            if let FieldKind::Vector(v) = f.kind {
                Some(v)
            } else {
                None
            }
        })
        .ok_or_else(|| {
            invalid(format!(
                "SEARCH_QUERY_BAD Vector field `{}` does not exist",
                display(opt.field)
            ))
        })?;
    if opt.ef.is_some() && vector.algorithm != Algorithm::Hnsw {
        return Err(invalid(
            "SEARCH_OPTION_INVALID Invalid option (EF_RUNTIME is only valid for HNSW indexes)",
        ));
    }
    if opt.rerank {
        return Err(invalid(
            "SEARCH_OPTION_INVALID Invalid option (RERANK is only valid for disk-based HNSW indexes)",
        ));
    }
    if opt.epsilon.is_some() && vector.algorithm == Algorithm::Flat {
        return Err(invalid(
            "SEARCH_OPTION_INVALID Invalid option (EPSILON is only valid for HNSW or SVS indexes)",
        ));
    }
    let mut query_options = settings.query(Some(settings.dialect.max(2)));
    let script = execution.budget.script();
    if script {
        let timeout = opt
            .timeout
            .filter(|&timeout| timeout > 0)
            .unwrap_or(50)
            .min(50);
        query_options.deadline = Some(started + std::time::Duration::from_millis(timeout as u64));
    }
    // Hybrid reports text query errors before an unknown scorer.
    let scorer = opt
        .scorer
        .map_or(Ok(settings.scorer), query::Scoring::parse);
    query_options.scorer = scorer
        .as_ref()
        .map_or_else(|_| Default::default(), |s| s.base);
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Parse arguments", 0);
    }
    let text_report =
        index.query_with_parameters(opt.text, None, query_options, &[], Some(&params))?;
    if let Some(trace) = profile.as_deref_mut() {
        trace.index(
            text_report.postings_read,
            text_report.prefix_expansions_limited,
        );
    }
    let mut text = text_report.matches;
    if script && text.len() > crate::script_budget::SCRIPT_COLLECTION_WORK {
        return Err(invalid("ERR script hybrid query exceeds work budget"));
    }
    query::apply_scorer(&mut text, scorer?, settings);
    text.sort_by(|a, b| b.score.total_cmp(&a.score));
    text.truncate(opt.window);
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Text query", text.len());
    }
    let vector_report = index.query_with_parameters(
        opt.filter,
        Some(Knn {
            field: opt.field,
            blob,
            count: if opt.radius.is_some() {
                opt.window
            } else {
                opt.count.min(opt.window)
            },
            ef: opt.ef,
            range: opt
                .radius
                .map(|radius| (radius, opt.epsilon.unwrap_or(0.01))),
        }),
        query_options,
        &[],
        Some(&params),
    )?;
    if let Some(trace) = profile.as_deref_mut() {
        trace.index(
            vector_report.postings_read,
            vector_report.prefix_expansions_limited,
        );
        trace.mark("Vector query", vector_report.matches.len());
    }
    let vectors = vector_report.matches;
    if script
        && text.len().saturating_add(vectors.len()) > crate::script_budget::SCRIPT_COLLECTION_WORK
    {
        return Err(invalid("ERR script hybrid query exceeds work budget"));
    }
    let mut fused = BTreeMap::<&[u8], Ranked<'_>>::new();
    for (rank, hit) in text.into_iter().enumerate() {
        let score = hit.score;
        fused.insert(
            hit.identity,
            Ranked {
                hit,
                text: Some((rank + 1, score)),
                vector: None,
            },
        );
    }
    for (rank, hit) in vectors.into_iter().enumerate() {
        let score = similarity(vector.metric, hit.distance.unwrap());
        if let Some(row) = fused.get_mut(hit.identity) {
            row.vector = Some((rank + 1, score));
        } else {
            fused.insert(
                hit.identity,
                Ranked {
                    hit,
                    text: None,
                    vector: Some((rank + 1, score)),
                },
            );
        }
    }
    let mut fused: Vec<_> = fused.into_values().collect();
    if script
        && fused.len().saturating_mul(steps.len().max(1))
            > crate::script_budget::SCRIPT_COLLECTION_WORK
    {
        return Err(invalid("ERR script hybrid query exceeds work budget"));
    }
    for row in &mut fused {
        row.hit.score = match opt.fusion {
            Fusion::Rrf(constant) => {
                row.text
                    .map_or(0., |(rank, _)| 1. / (constant + rank as f64))
                    + row
                        .vector
                        .map_or(0., |(rank, _)| 1. / (constant + rank as f64))
            }
            Fusion::Linear(alpha, beta) => {
                alpha * row.text.map_or(0., |(_, score)| score)
                    + beta * row.vector.map_or(0., |(_, score)| score)
            }
        };
    }
    if !opt.no_sort {
        fused.sort_by(|a, b| {
            b.hit
                .score
                .total_cmp(&a.hit.score)
                .then_with(|| {
                    index
                        .document_sequence(a.hit.identity)
                        .cmp(&index.document_sequence(b.hit.identity))
                })
                .then(a.hit.name.cmp(b.hit.name))
        });
    }
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Fusion", fused.len());
    }
    let explicit_load = steps
        .iter()
        .any(|s| matches!(s, Step::LoadAll | Step::Load(_)));
    // HYBRID's LOAD declarations belong to the fused-row input. An APPLY or
    // FILTER may therefore reference a field declared by a later LOAD option.
    steps.sort_by_key(|step| !matches!(step, Step::LoadAll | Step::Load(_)));
    let score_name = opt.score_alias.unwrap_or(b"__score");
    let seeds = fused
        .iter()
        .map(|row| {
            let mut values = vec![
                (b"__key".to_vec(), Value::Bytes(Cow::Borrowed(row.hit.name))),
                (score_name.to_vec(), Value::Number(row.hit.score)),
            ];
            let mut visible = Vec::new();
            if let (Some(alias), Some((_, score))) = (opt.text_alias, row.text) {
                values.push((alias.to_vec(), Value::Number(score)));
                visible.push(alias.to_vec());
            }
            if !explicit_load {
                visible.push(b"__key".to_vec());
            }
            if !explicit_load || opt.score_alias.is_some() {
                visible.push(score_name.to_vec());
            }
            if let (Some(alias), Some((_, score))) = (opt.vector_alias, row.vector) {
                values.push((alias.to_vec(), Value::Number(score)));
                visible.push(alias.to_vec());
            }
            Seed {
                hit: &row.hit,
                values,
                visible,
            }
        })
        .collect();
    let mut names = vec![b"__key".as_slice(), score_name];
    names.extend(opt.text_alias);
    names.extend(opt.vector_alias);
    if !steps.iter().any(|s| matches!(s, Step::Limit(..))) {
        steps.push(Step::Limit(0, 10));
    }
    let result = aggregate::evaluate(
        db,
        id,
        index,
        seeds,
        steps,
        aggregate::Evaluation {
            page,
            query_fields: &names,
            expose_implicit: false,
            input: aggregate::Input::Fused,
            dialect: settings.dialect,
            prefix_expansions_limited: text_report.prefix_expansions_limited
                || vector_report.prefix_expansions_limited,
            settings,
            script,
        },
    )?;
    let count = result.rows.len();
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Aggregate", count);
    }
    if opt
        .timeout
        .is_some_and(|timeout| timeout > 0 && started.elapsed().as_millis() > timeout as u128)
    {
        return Err(invalid("SEARCH_TIMEDOUT Timeout limit was reached"));
    }
    #[cfg(feature = "lua")]
    if let Some(project) = execution.sink.as_deref_mut() {
        let bound = aggregate::reply_bound(&result.rows, version, false)?;
        let mut page = Some(HybridPage {
            rows: result.rows,
            total: result.total,
            limited: result.prefix_expansions_limited,
            expand: opt.expand,
            elapsed: started.elapsed().as_secs_f64() * 1000.,
            bound,
        });
        let read = crate::engine::ReadReply::Hybrid(&mut page);
        if let Some(trace) = profile.as_deref_mut() {
            trace.mark("Project", count);
            return super::profile::emit_projected(trace, true, version, out, read, project);
        }
        project(out, read);
        return Ok(());
    }
    emit(result, opt.expand, version, started, out)?;
    if let Some(trace) = profile {
        trace.mark("Serialize", count);
    }
    Ok(())
}
#[cfg(feature = "lua")]
pub struct HybridPage {
    pub(crate) rows: Vec<aggregate::Values>,
    pub(crate) total: usize,
    pub(crate) limited: bool,
    pub(crate) expand: bool,
    pub(crate) elapsed: f64,
    pub(crate) bound: usize,
}
#[cfg(feature = "lua")]
impl HybridPage {
    pub(crate) fn append(&self, out: &mut Vec<u8>, version: RespVersion) -> io::Result<()> {
        wire_hybrid(
            &self.rows,
            self.total,
            self.limited,
            self.expand,
            version,
            || self.elapsed,
            out,
        )
    }
}

fn emit(
    result: aggregate::Results,
    expand: bool,
    version: RespVersion,
    started: Instant,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    wire_hybrid(
        &result.rows,
        result.total,
        result.prefix_expansions_limited,
        expand,
        version,
        || started.elapsed().as_secs_f64() * 1000.,
        out,
    )
}

fn wire_hybrid(
    rows: &[aggregate::Values],
    total: usize,
    limited: bool,
    expand: bool,
    version: RespVersion,
    elapsed: impl FnOnce() -> f64,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let modern = version == RespVersion::Resp3;
    header(
        out,
        if modern { b'%' } else { b'*' },
        if modern { 4 } else { 8 },
    );
    out.extend_from_slice(b"+total_results\r\n");
    resp::int(out, total as i64);
    out.extend_from_slice(b"+results\r\n");
    header(out, b'*', rows.len());
    for row in rows {
        header(
            out,
            if modern { b'%' } else { b'*' },
            row.len() * if modern { 1 } else { 2 },
        );
        for (name, value) in row {
            if out
                .len()
                .saturating_add(name.len())
                .saturating_add(value.size())
                > crate::limits::MAX_FRAME
            {
                return Err(invalid("ERR search reply exceeds service limit"));
            }
            resp::bulk(out, Some(name));
            value.emit(out, version, expand)?;
        }
    }
    out.extend_from_slice(b"+warnings\r\n");
    query::emit_warnings(out, limited);
    out.extend_from_slice(b"+execution_time\r\n");
    let elapsed = nazo_state::native::format_float(elapsed());
    if modern {
        out.push(b',');
        out.extend_from_slice(elapsed.as_bytes());
        out.extend_from_slice(b"\r\n");
    } else {
        resp::bulk(out, Some(elapsed.as_bytes()));
    }
    Ok(())
}
