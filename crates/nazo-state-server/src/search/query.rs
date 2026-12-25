use super::{Cursor, header, invalid, parse_usize, projection::Sink};
use crate::commands::CommandBudget as _;
use crate::{engine::Engine, resp::bulk, resp_codec::RespVersion};
use nazo_state::native::search::{
    DocumentKind, FieldKind, Knn, QueryFilter, Schema, SearchIndex, SearchMatch, SearchValue,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(Default)]
struct Options<'a> {
    language: Option<nazo_state::native::search::Language>,
    params: BTreeMap<&'a [u8], &'a [u8]>,
    fields: Option<Vec<(&'a [u8], &'a [u8])>>,
    skip: usize,
    limit: Option<usize>,
    sort: Option<(&'a [u8], bool)>,
    no_content: bool,
    with_scores: bool,
    with_payloads: bool,
    with_sortkeys: bool,
    explain_scores: bool,
    payload: Option<&'a [u8]>,
    scorer: Scoring,
    dialect: u8,
    verbatim: bool,
    no_stopwords: bool,
    slop: Option<usize>,
    in_order: bool,
    in_fields: Option<Vec<&'a [u8]>>,
    keys: Option<BTreeSet<&'a [u8]>>,
    filters: Vec<QueryFilter<'a>>,
    empty_filter_value: bool,
    expander: nazo_state::native::search::Expander,
    count: Option<bool>,
    expand: bool,
    timeout: Option<u64>,
    deadline: Option<std::time::Instant>,
    presentation: super::presentation::Presentation<'a>,
}
fn limit_number(raw: &[u8]) -> io::Result<usize> {
    let invalid_number = || invalid("SEARCH_PARSE_ARGS LIMIT needs two numeric arguments");
    let raw = std::str::from_utf8(raw).map_err(|_| invalid_number())?;
    // Parse exact integers first so i64::MAX is not rounded up by f64.
    if let Ok(n) = raw.parse::<i64>() {
        return usize::try_from(n).map_err(|_| invalid_number());
    }
    let n = raw.parse::<f64>().map_err(|_| invalid_number())?;
    if !(0.0..i64::MAX as f64).contains(&n) || n.fract() != 0.0 {
        return Err(invalid_number());
    }
    usize::try_from(n as i64).map_err(|_| invalid_number())
}

fn geo_filter<'a>(c: &mut Cursor<'a>, opt: &mut Options<'a>) -> io::Result<()> {
    c.end(5)
        .map_err(|_| invalid("SEARCH_PARSE_ARGS GEOFILTER requires 5 arguments"))?;
    let field = c.get()?;
    let mut number = |label: &str| -> io::Result<f64> {
        let raw = c.get()?;
        if raw.is_empty() {
            opt.empty_filter_value = true;
            return Ok(0.);
        }
        let Some(number) = std::str::from_utf8(raw)
            .ok()
            .and_then(|s| s.trim_start().parse::<f64>().ok())
            .filter(|n| !n.is_nan())
        else {
            return Err(invalid(format!(
                "SEARCH_PARSE_ARGS Bad arguments for <{label}>: Could not convert argument to expected type"
            )));
        };
        Ok(number)
    };
    let longitude = number("lon")?;
    let latitude = number("lat")?;
    let radius = number("radius")?;
    let raw = c.get()?;
    let unit = ["m", "km", "ft", "mi"]
        .into_iter()
        .find(|unit| raw.eq_ignore_ascii_case(unit.as_bytes()))
        .ok_or_else(|| {
            invalid(format!(
                "SEARCH_PARSE_ARGS Unknown distance unit {}",
                String::from_utf8_lossy(raw)
            ))
        })?;
    opt.filters.push(QueryFilter::Geo {
        field,
        center: nazo_state::native::GeoPoint {
            longitude,
            latitude,
        },
        radius,
        unit,
    });
    Ok(())
}

fn return_fields<'a>(c: &mut Cursor<'a>, opt: &mut Options<'a>) -> io::Result<()> {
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
    Ok(())
}

fn sort_by<'a>(c: &mut Cursor<'a>, opt: &mut Options<'a>) -> io::Result<()> {
    let src = c.get()?;
    let desc = c.eat(b"DESC");
    if !desc {
        c.eat(b"ASC");
    }
    opt.sort = Some((src, desc));
    Ok(())
}

fn numeric_filter<'a>(c: &mut Cursor<'a>, opt: &mut Options<'a>) -> io::Result<()> {
    c.end(3)
        .map_err(|_| invalid("SEARCH_PARSE_ARGS FILTER requires 3 arguments"))?;
    let field = c.get()?;
    let lower = c.get()?;
    let upper = c.get()?;
    opt.empty_filter_value |= lower.is_empty() || upper.is_empty();
    opt.filters.push(QueryFilter::Numeric {
        field,
        lower: numeric_bound(lower, true)?,
        upper: numeric_bound(upper, false)?,
    });

    Ok(())
}

fn result_format<'a>(c: &mut Cursor<'a>, opt: &mut Options<'a>) -> io::Result<()> {
    let raw = c
        .get()
        .map_err(|_| invalid("SEARCH_VALUE_BAD Need an argument for FORMAT"))?;
    opt.expand = if raw.eq_ignore_ascii_case(b"EXPAND") {
        true
    } else if raw.eq_ignore_ascii_case(b"STRING") {
        false
    } else {
        return Err(invalid(format!(
            "SEARCH_PARSE_ARGS FORMAT {} is not supported",
            String::from_utf8_lossy(raw)
        )));
    };

    Ok(())
}

fn query_timeout<'a>(c: &mut Cursor<'a>, opt: &mut Options<'a>) -> io::Result<()> {
    let raw = c
        .get()
        .map_err(|_| invalid("SEARCH_PARSE_ARGS Need argument for TIMEOUT"))?;
    let value = std::str::from_utf8(raw)
        .ok()
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|n| *n >= 0)
        .ok_or_else(|| invalid("SEARCH_PARSE_ARGS TIMEOUT requires a non negative integer."))?;
    opt.timeout = Some(value as u64);

    Ok(())
}

pub(super) fn parameters<'a>(
    c: &mut Cursor<'a>,
    params: &mut BTreeMap<&'a [u8], &'a [u8]>,
) -> io::Result<()> {
    let n = c.number()?;
    let end = c.end(n)?;
    if !n.is_multiple_of(2) {
        return Err(invalid("ERR invalid PARAMS count"));
    }
    while c.i < end {
        params.insert(c.get()?, c.get()?);
    }

    Ok(())
}

fn option_argument<'a>(c: &mut Cursor<'a>, name: &str) -> io::Result<&'a [u8]> {
    c.get().map_err(|_| {
        invalid(format!(
            "SEARCH_PARSE_ARGS Bad arguments for {name}: Expected an argument, but none provided"
        ))
    })
}

fn slop(c: &mut Cursor<'_>) -> io::Result<Option<usize>> {
    let raw = option_argument(c, "SLOP")?;
    let value = std::str::from_utf8(raw).ok().and_then(|raw| raw.parse::<i32>().ok())
        .ok_or_else(|| invalid("SEARCH_PARSE_ARGS Bad arguments for SLOP: Could not convert argument to expected type"))?;
    Ok(usize::try_from(value).ok())
}

fn counted_arguments<'a, T: FromIterator<&'a [u8]>>(c: &mut Cursor<'a>) -> io::Result<T> {
    let count = c.number()?;
    let end = c.end(count)?;
    let arguments = (c.i..end).map(|i| c.a.at(i)).collect();
    c.i = end;
    Ok(arguments)
}

fn options<'a>(c: &mut Cursor<'a>, settings: &super::config::Settings) -> io::Result<Options<'a>> {
    let mut opt = Options {
        dialect: settings.dialect,
        scorer: settings.scorer,
        ..Options::default()
    };
    let mut language = None;
    while c.more() {
        let position = c.i;
        match c.get()? {
            word if word.eq_ignore_ascii_case(b"VERBATIM") => {
                opt.verbatim = true;
            }
            word if word.eq_ignore_ascii_case(b"HIGHLIGHT") => {
                opt.presentation.parse(c, true)?;
            }
            word if word.eq_ignore_ascii_case(b"SUMMARIZE") => {
                opt.presentation.parse(c, false)?;
            }
            word if word.eq_ignore_ascii_case(b"EXPANDER") => {
                let name = option_argument(c, "EXPANDER")?;
                opt.expander = nazo_state::native::search::Expander::parse(name);
            }
            word if word.eq_ignore_ascii_case(b"WITHCOUNT") => {
                opt.count = Some(true);
            }
            word if word.eq_ignore_ascii_case(b"WITHOUTCOUNT") => {
                opt.count = Some(false);
            }
            word if word.eq_ignore_ascii_case(b"TIMEOUT") => query_timeout(c, &mut opt)?,
            word if word.eq_ignore_ascii_case(b"FORMAT") => result_format(c, &mut opt)?,
            word if word.eq_ignore_ascii_case(b"NOSTOPWORDS") => {
                opt.no_stopwords = true;
            }
            word if word.eq_ignore_ascii_case(b"LANGUAGE") => {
                language = Some(language_argument(c)?);
            }
            word if word.eq_ignore_ascii_case(b"INORDER") => {
                opt.in_order = true;
            }
            word if word.eq_ignore_ascii_case(b"SLOP") => {
                opt.slop = slop(c)?;
            }
            word if word.eq_ignore_ascii_case(b"FILTER") => numeric_filter(c, &mut opt)?,
            word if word.eq_ignore_ascii_case(b"GEOFILTER") => {
                geo_filter(c, &mut opt)?;
            }
            word if word.eq_ignore_ascii_case(b"INFIELDS") => {
                opt.in_fields = Some(counted_arguments(c)?);
            }
            word if word.eq_ignore_ascii_case(b"INKEYS") => {
                opt.keys = Some(counted_arguments(c)?);
            }
            word if word.eq_ignore_ascii_case(b"PARAMS") => parameters(c, &mut opt.params)?,
            word if word.eq_ignore_ascii_case(b"RETURN") => {
                return_fields(c, &mut opt)?;
            }
            word if word.eq_ignore_ascii_case(b"LIMIT") => {
                c.end(2)
                    .map_err(|_| invalid("SEARCH_PARSE_ARGS LIMIT requires two arguments"))?;
                opt.skip = limit_number(c.get()?)?;
                opt.limit = Some(limit_number(c.get()?)?);
            }
            word if word.eq_ignore_ascii_case(b"WITHPAYLOADS") => {
                opt.with_payloads = true;
            }
            word if word.eq_ignore_ascii_case(b"WITHSORTKEYS") => {
                opt.with_sortkeys = true;
            }
            word if word.eq_ignore_ascii_case(b"EXPLAINSCORE") => {
                opt.explain_scores = true;
            }
            word if word.eq_ignore_ascii_case(b"PAYLOAD") => {
                opt.payload = Some(c.get()?);
            }
            word if word.eq_ignore_ascii_case(b"WITHSCORES") => {
                opt.with_scores = true;
            }
            word if word.eq_ignore_ascii_case(b"SCORER") => {
                opt.scorer = Scoring::parse(c.get()?)?;
            }
            word if word.eq_ignore_ascii_case(b"NOCONTENT") => {
                opt.no_content = true;
            }
            word if word.eq_ignore_ascii_case(b"SORTBY") => {
                sort_by(c, &mut opt)?;
            }
            word if word.eq_ignore_ascii_case(b"DIALECT") => {
                opt.dialect = dialect(c)?;
                if opt.expand && opt.dialect < 3 {
                    return Err(invalid(
                        "SEARCH_LIMIT_OVER EXPAND format requires dialect 3 or greater",
                    ));
                }
            }
            keyword => return Err(super::unknown_argument(keyword, position)),
        }
    }
    opt.language = language.map(parse_language).transpose()?;
    if opt.explain_scores && !opt.with_scores {
        return Err(invalid(
            "SEARCH_PARSE_ARGS EXPLAINSCORE must be accompanied with WITHSCORES",
        ));
    }
    if opt.limit == Some(0) && opt.skip != 0 {
        return Err(invalid(
            "SEARCH_LIMIT_OVER The `offset` of the LIMIT must be 0 when `num` is 0",
        ));
    }
    Ok(opt)
}

pub(super) fn language_argument<'a>(c: &mut Cursor<'a>) -> io::Result<&'a [u8]> {
    c.get().map_err(|_| {
        invalid(
            "SEARCH_PARSE_ARGS Bad arguments for LANGUAGE: Expected an argument, but none provided",
        )
    })
}
pub(super) fn parse_language(raw: &[u8]) -> io::Result<nazo_state::native::search::Language> {
    nazo_state::native::search::Language::parse(raw)
        .ok_or_else(|| invalid("SEARCH_QUERY_BAD No such language"))
}

fn numeric_bound(raw: &[u8], lower: bool) -> io::Result<(f64, bool)> {
    let (raw, inclusive) = raw
        .strip_prefix(b"(")
        .map_or((raw, true), |raw| (raw, false));
    let infinity = if lower {
        raw.eq_ignore_ascii_case(b"-inf")
    } else {
        raw.strip_prefix(b"+")
            .unwrap_or(raw)
            .eq_ignore_ascii_case(b"inf")
    };
    let value = if infinity {
        Some(if lower {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        })
    } else if raw.is_empty() {
        Some(0.)
    } else {
        std::str::from_utf8(raw)
            .ok()
            .and_then(|raw| raw.trim_start().parse::<f64>().ok())
            .filter(|n| !n.is_infinite())
    };
    value.map(|value| (value, inclusive)).ok_or_else(|| {
        invalid(format!(
            "SEARCH_PARSE_ARGS Bad {} range: {}",
            if lower { "lower" } else { "upper" },
            String::from_utf8_lossy(raw)
        ))
    })
}

fn validate_filters(opt: &Options<'_>, dialect: u8) -> io::Result<()> {
    if dialect >= 2 && opt.empty_filter_value {
        return Err(invalid(
            "SEARCH_PARSE_ARGS Numeric/Geo filter value/s cannot be empty",
        ));
    }
    Ok(())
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
    dialect: u8,
    params: &BTreeMap<&'a [u8], &'a [u8]>,
) -> io::Result<ParsedQuery<'a>> {
    // The legacy query grammar has attributes but no vector clauses.
    // Let it report the first invalid token, even if a later token is '$'.
    if dialect == 1 {
        return Ok((Cow::Borrowed(expr), None, Vec::new()));
    }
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
    let Some(at) = expr.windows(2).enumerate().find_map(|(at, s)| {
        (s == b"=>" && expr[at + 2..].trim_ascii_start().starts_with(b"[")).then_some(at)
    }) else {
        return Ok((Cow::Borrowed(expr), None, Vec::new()));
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
        Cow::Borrowed(filter),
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
    let mut query = settings.query(Some(opt.dialect));
    query.language = opt.language;
    query.verbatim = opt.verbatim;
    query.expander = opt.expander;
    query.optimize = opt.count.map(|count| !count);
    query.deadline = opt.deadline;
    query.collect_text_matches = opt.presentation.requested() && !opt.no_content;
    query.no_stopwords = opt.no_stopwords;
    query.slop = opt.slop;
    query.in_order = opt.in_order;
    query.scorer = opt.scorer.base;
    query.explain_scores = opt.explain_scores;
    query.scores_requested = opt.with_scores;
    query
}

pub(super) fn explain(
    index: &SearchIndex,
    mut c: Cursor<'_>,
    lines: bool,
    out: &mut Vec<u8>,
    settings: &super::config::Settings,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    use std::fmt::Write;
    let expression = c.get()?;
    if let Some((work, frame)) = execution
        .budget
        .collection_work()
        .zip(execution.budget.reply_frame())
    {
        let input =
            c.a.tail(2)
                .fold(0usize, |sum, item| sum.saturating_add(item.len() + 1));
        let schema = index.schema();
        let fields = schema.fields.iter().fold(0usize, |sum, field| {
            sum.saturating_add(field.name.len() + 8)
        });
        let groups = schema.synonyms.iter().fold(0usize, |sum, (group, _)| {
            sum.saturating_add(group.len() + 32)
        });
        // Native plan rendering repeats field labels and may expand each
        // input token into every synonym group. Bound the possible work
        // from the source bytes before parsing or allocating the plan.
        let upper = input.saturating_mul(fields.saturating_add(groups).saturating_add(128));
        if input > work || upper > frame {
            return Err(invalid("ERR script search plan exceeds work budget"));
        }
    }
    let opt = options(&mut c, settings)?;
    let options = native_options(&opt, settings);
    validate_filters(&opt, options.dialect)?;
    let (filter, vector, label) = parse(expression, options.dialect, &opt.params)?;
    let text = index.explain_with_parameters(&filter, options, &opt.filters, Some(&opt.params))?;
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
    if execution.budget.reply_limits().is_some_and(|limits| {
        text.len() > limits.value_bytes
            || (lines && text.split('\n').count() >= limits.nodes)
            || text.len().saturating_mul(2).saturating_add(if lines {
                text.split('\n').count().saturating_mul(3) + 8
            } else {
                16
            }) > limits.frame_bytes
    }) {
        return Err(invalid("ERR search reply exceeds budget"));
    }
    #[cfg(feature = "lua")]
    if let Some(emit) = execution.sink.as_deref_mut() {
        let mut text = text;
        emit(out, crate::engine::ReadReply::SearchPlan(&mut text, lines));
        return Ok(());
    }
    wire_explain(&text, lines, out);
    Ok(())
}

pub(crate) fn wire_explain(text: &str, lines: bool, out: &mut Vec<u8>) {
    if lines {
        header(out, b'*', text.split('\n').count());
        for line in text.split('\n') {
            out.push(b'+');
            for byte in line.bytes() {
                if byte == b'\r' {
                    out.extend_from_slice(b"\\r");
                } else {
                    out.push(byte);
                }
            }
            out.extend_from_slice(b"\r\n");
        }
    } else {
        bulk(out, Some(text.as_bytes()));
    }
}

pub(super) use nazo_state::native::search::expression::format_number as score;

#[derive(Clone)]
pub(super) enum ReturnedValue<'a> {
    Bytes(Cow<'a, [u8]>),
    Null,
    Expanded(super::expression::Value<'a>),
    Json(Cow<'a, [u8]>),
}
impl ReturnedValue<'_> {
    pub(super) fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(value) | Self::Json(value) => Some(value),
            Self::Null => None,
            Self::Expanded(_) => None,
        }
    }
}
pub(super) fn sorting_value<'a>(
    doc: &'a SearchMatch<'_>,
    schema: &Schema,
    name: &[u8],
) -> io::Result<Option<ReturnedValue<'a>>> {
    doc.project_expression(schema, name, 3, true).map(|value| {
        value.map(|value| match value.into_logical().output() {
            Some(value) => ReturnedValue::Bytes(Cow::Owned(value)),
            None => ReturnedValue::Null,
        })
    })
}
pub(super) fn field_value<'a>(
    doc: &'a SearchMatch<'_>,
    schema: &Schema,
    name: &[u8],
) -> io::Result<Option<ReturnedValue<'a>>> {
    let Some(value) = doc.project_value(schema, name)? else {
        return Ok(None);
    };
    let value = match value {
        SearchValue::Null => return Ok(Some(ReturnedValue::Null)),
        SearchValue::Number(value) => Cow::Owned(score(value).into_bytes()),
        SearchValue::Bytes(value)
            if schema
                .fields
                .iter()
                .any(|f| f.name == name && matches!(f.kind, FieldKind::Numeric))
                && !(schema.source == DocumentKind::Json && value.starts_with(b"[")) =>
        {
            let number = nazo_state::native::parse_float(&value)
                .map_err(|_| invalid("SEARCH_NUMERIC_VALUE_INVALID Invalid numeric value"))?;
            Cow::Owned(score(number).into_bytes())
        }
        SearchValue::Bytes(value) => value,
    };
    Ok(Some(ReturnedValue::Bytes(value)))
}

pub(super) fn sortable_value(schema: &Schema, name: &[u8]) -> bool {
    schema
        .fields
        .iter()
        .any(|field| field.name == name && retains_sortable_value(schema.source, field))
}

pub(super) fn retains_sortable_value(
    source: DocumentKind,
    field: &nazo_state::native::search::Field,
) -> bool {
    field.options.sortable
        && (field.options.unnormalized
            || source == DocumentKind::Json
            || matches!(field.kind, FieldKind::Numeric | FieldKind::GeoShape(_)))
}

#[derive(Clone, Copy)]
enum ProjectionColumn {
    Field,
    SortKey,
}

fn returned_value<'a>(
    indexed: &'a SearchMatch<'_>,
    current: &'a SearchMatch<'_>,
    schema: &Schema,
    source: &[u8],
    opt: &Options<'_>,
    column: ProjectionColumn,
) -> io::Result<Option<ReturnedValue<'a>>> {
    if schema.fields.iter().any(|field| {
        field.name == source
            && field.options.sortable
            && matches!(field.kind, FieldKind::GeoShape(_))
    }) {
        return Ok(None);
    }
    let multiple = opt.dialect >= 3;
    let sorting = matches!(column, ProjectionColumn::SortKey);
    let retained = sortable_value(schema, source);
    let doc = if retained { indexed } else { current };
    if schema.source == DocumentKind::Json {
        let dialect = if multiple { 3 } else { 1 };
        let mut value =
            doc.project_expression(schema, source, dialect, retained && (multiple || sorting))?;
        if value.is_none() && !sorting {
            value = current.project_expression(schema, source, dialect, false)?;
        }
        if opt.expand {
            return Ok(value.map(ReturnedValue::Expanded));
        }
        Ok(value.map(|value| {
            if sorting && !multiple {
                return match value.into_logical().output() {
                    Some(value) => ReturnedValue::Bytes(Cow::Owned(value)),
                    None => ReturnedValue::Null,
                };
            }
            match value {
                super::expression::Value::Dual(value) => ReturnedValue::Bytes(value.rendered),
                value => match value.output() {
                    Some(value) => ReturnedValue::Bytes(Cow::Owned(value)),
                    None => ReturnedValue::Null,
                },
            }
        }))
    } else if sorting {
        sorting_value(doc, schema, source)
    } else {
        field_value(doc, schema, source)
    }
}

#[allow(clippy::too_many_arguments)]
fn project_fields<'a>(
    doc: &'a SearchMatch<'_>,
    indexed: &'a SearchMatch<'_>,
    schema: &'a Schema,
    label: &'a [u8],
    opt: &'a Options<'_>,
    index: &'a SearchIndex,
    text_matches: Option<&'a nazo_state::native::search::TextMatches>,
    remaining: usize,
) -> io::Result<Vec<(&'a [u8], ReturnedValue<'a>)>> {
    let mut values = Vec::new();
    let multiple = opt.dialect >= 3;
    if let Some(fields) = &opt.fields {
        // The vector pipeline registers its computed result before document
        // loaders. RETURN selects that existing output name; AS creates a
        // document lookup rather than an alias of the computed distance.
        if fields.iter().any(|(_, alias)| *alias == label)
            && let Some(distance) = doc.distance
        {
            values.push((
                label,
                ReturnedValue::Bytes(Cow::Owned(score(distance).into_bytes())),
            ));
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
            if let Some(value) = returned_value(
                indexed,
                doc,
                schema,
                if retained { by } else { source },
                opt,
                ProjectionColumn::SortKey,
            )? {
                values.push((by, value));
            }
        }
        for &(source, alias) in fields {
            if (alias == label && doc.distance.is_some())
                || opt.sort.is_some_and(|(by, _)| by == alias && by != label)
            {
                continue;
            }
            if let Some(value) =
                returned_value(indexed, doc, schema, source, opt, ProjectionColumn::Field)?
            {
                values.push((alias, value));
            }
        }
    } else {
        if !label.is_empty()
            && let Some(n) = doc.distance
        {
            values.push((
                label,
                ReturnedValue::Bytes(Cow::Owned(score(n).into_bytes())),
            ));
        }
        if let Some((by, _)) = opt.sort
            && by != label
            && let Some(value) =
                returned_value(indexed, doc, schema, by, opt, ProjectionColumn::SortKey)?
        {
            values.push((by, value));
        }
        for (key, value) in doc.content_fields()? {
            if schema.source == DocumentKind::Hash
                && [
                    schema.options.language_field.as_deref(),
                    schema.options.score_field.as_deref(),
                    schema.options.payload_field.as_deref(),
                ]
                .into_iter()
                .flatten()
                .any(|metadata| metadata == key)
            {
                continue;
            }
            let value = if multiple && schema.source == DocumentKind::Json {
                let mut values = Vec::with_capacity(value.len() + 2);
                values.push(b'[');
                values.extend_from_slice(value);
                values.push(b']');
                Cow::Owned(values)
            } else {
                Cow::Borrowed(value)
            };
            // LOAD * retains the lookup slot's position but returns the raw
            // hash value, including its original numeric spelling.
            let value = if opt.expand {
                ReturnedValue::Json(value)
            } else {
                ReturnedValue::Bytes(value)
            };
            if let Some((_, prior)) = values.iter_mut().find(|(name, _)| *name == key) {
                *prior = value;
            } else {
                values.push((key, value));
            }
        }
    }
    if opt.presentation.requested() {
        values.sort_by_key(|(name, _)| {
            opt.presentation
                .fields()
                .position(|field| field == *name)
                .unwrap_or(usize::MAX)
        });
    }
    if let Some(text_matches) = text_matches {
        for (name, data) in &mut values {
            let settings = opt.presentation.settings(name);
            if settings.highlight.is_none() && settings.summary.is_none() {
                continue;
            }
            let source = opt
                .fields
                .as_ref()
                .and_then(|fields| fields.iter().find(|(_, alias)| alias == name))
                .map_or(*name, |(source, _)| *source);
            // An output alias is a new lookup slot. Byte offsets are attached
            // to schema names, so aliases can be summarized but do not inherit
            // another field's highlighting offsets.
            let field_name = *name;
            let limit = remaining;
            let rendered = if schema.source == DocumentKind::Json {
                let projected = doc.project_expression(schema, source, 3, false)?;
                let Some(super::expression::Value::Bytes(raw)) =
                    projected.as_ref().map(|value| value.logical())
                else {
                    continue;
                };
                let spans = index.text_spans(
                    text_matches,
                    indexed,
                    field_name,
                    raw,
                    crate::limits::MAX_FRAME,
                )?;
                settings.render(raw, &spans, limit, opt.deadline)?
            } else if let Some(raw) = data.as_bytes() {
                let spans = index.text_spans(
                    text_matches,
                    indexed,
                    field_name,
                    raw,
                    crate::limits::MAX_FRAME,
                )?;
                settings.render(raw, &spans, limit, opt.deadline)?
            } else {
                None
            };
            if let Some(rendered) = rendered {
                *data = ReturnedValue::Bytes(Cow::Owned(rendered));
            }
        }
    }
    Ok(values)
}

#[allow(clippy::too_many_arguments)]
fn emit_fields(
    out: &mut impl Sink,
    v: RespVersion,
    doc: &SearchMatch<'_>,
    indexed: &SearchMatch<'_>,
    schema: &Schema,
    label: &[u8],
    opt: &Options<'_>,
    index: &SearchIndex,
    text_matches: Option<&nazo_state::native::search::TextMatches>,
) -> io::Result<()> {
    let values = project_fields(
        doc,
        indexed,
        schema,
        label,
        opt,
        index,
        text_matches,
        out.limit().saturating_sub(out.size()),
    )?;
    if v == RespVersion::Resp3 {
        out.text(b'+', b"extra_attributes");
        out.aggregate(b'%', values.len());
    } else {
        out.aggregate(b'*', values.len() * 2);
    }
    for (k, data) in values {
        if out
            .size()
            .saturating_add(k.len())
            .saturating_add(data.as_bytes().map_or(0, <[u8]>::len))
            > out.limit()
        {
            return Err(invalid("ERR search reply exceeds service limit"));
        }
        out.text(b'$', k);
        match &data {
            ReturnedValue::Expanded(value) => super::expression::emit_expanded(value, out)?,
            ReturnedValue::Json(value) => super::expression::emit_json(value, out)?,
            ReturnedValue::Bytes(value) => {
                out.text(b'$', value);
            }
            ReturnedValue::Null => out.null(v),
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ScoreMode {
    Native,
    Document,
    Hamming,
    Norm,
    Tanh,
}
#[derive(Clone, Copy)]
pub(crate) struct Scoring {
    pub(super) base: nazo_state::native::search::Scorer,
    mode: ScoreMode,
    pub(super) name: &'static [u8],
}
impl Default for Scoring {
    fn default() -> Self {
        Self::DEFAULT
    }
}
impl Scoring {
    pub(super) const DEFAULT: Self = Self {
        base: nazo_state::native::search::Scorer::Bm25Std,
        mode: ScoreMode::Native,
        name: b"BM25STD",
    };
    pub(super) fn parse(raw: &[u8]) -> io::Result<Self> {
        let (name, base) = nazo_state::native::search::Scorer::resolve(raw)
            .ok_or_else(|| invalid("SEARCH_SCORER_UNRECOGNIZED Unknown scorer type"))?;
        let mode = match name {
            b"BM25STD.NORM" => ScoreMode::Norm,
            b"BM25STD.TANH" => ScoreMode::Tanh,
            b"DOCSCORE" => ScoreMode::Document,
            b"HAMMING" => ScoreMode::Hamming,
            _ => ScoreMode::Native,
        };
        Ok(Self { base, mode, name })
    }
}
pub(super) fn apply_scorer(
    results: &mut [SearchMatch<'_>],
    scorer: Scoring,
    settings: &super::config::Settings,
) {
    match scorer.mode {
        ScoreMode::Native => {}
        ScoreMode::Document => {
            for hit in results {
                hit.score = hit.docscore;
            }
        }
        ScoreMode::Hamming => {
            for hit in results {
                hit.score = 0.;
            }
        }
        ScoreMode::Norm => {
            let max = results.iter().map(|h| h.score).fold(0., f64::max);
            for hit in results {
                let original = hit.score;
                hit.score = if max == 0. { 0. } else { hit.score / max };
                if let Some(explanation) = &mut hit.explanation {
                    explanation.description = format!(
                        "Final BM25STD.NORM: {:.2} = Original Score: {original:.2} / Max Score: {max:.2}",
                        hit.score
                    );
                }
            }
        }
        ScoreMode::Tanh => {
            for hit in results {
                let original = hit.score;
                hit.score = (hit.score / settings.tanh_factor as f64).tanh();
                if let Some(explanation) = hit.explanation.take() {
                    hit.explanation = Some(nazo_state::native::search::ScoreExplanation {
                        description: format!(
                            "Final Normalized BM25 : tanh(stretch factor 1/{} * Final BM25 {original:.2})",
                            settings.tanh_factor
                        ),
                        children: vec![explanation],
                    });
                }
            }
        }
    }
}
#[allow(clippy::too_many_arguments)]
pub(super) fn execute_with_budget(
    db: &impl Engine,
    id: nazo_state::DatabaseId,
    index: &mut SearchIndex,
    c: Cursor<'_>,
    v: RespVersion,
    out: &mut Vec<u8>,
    settings: &super::config::Settings,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    execute_mode(db, id, index, c, v, out, settings, None, None, execution)
}
type PreparedQuery<'a> = (Options<'a>, Cow<'a, [u8]>, Option<Knn<'a>>, Vec<u8>);
fn prepare<'a>(
    mut c: Cursor<'a>,
    v: RespVersion,
    settings: &super::config::Settings,
    schema: &Schema,
) -> io::Result<PreparedQuery<'a>> {
    let expression = c.get()?;
    let mut opt = options(&mut c, settings)?;
    let timeout = opt.timeout.unwrap_or(settings.timeout);
    opt.deadline = (timeout != 0)
        .then(|| std::time::Instant::now().checked_add(std::time::Duration::from_millis(timeout)))
        .flatten();
    let dialect = opt.dialect;
    validate_filters(&opt, dialect)?;
    settings.limit(opt.skip, opt.limit.unwrap_or(0), false)?;
    let (filter, knn, label) = parse(expression, dialect, &opt.params)?;
    let filter = scoped_filter(filter, opt.in_fields.as_deref());
    opt.presentation.validate(schema, opt.fields.as_deref())?;
    if opt.expand {
        if v != RespVersion::Resp3 {
            return Err(invalid(
                "SEARCH_VALUE_BAD EXPAND format is only supported with RESP3",
            ));
        }
        if schema.source != DocumentKind::Json {
            return Err(invalid(
                "SEARCH_VALUE_BAD EXPAND format is only supported with JSON",
            ));
        }
        opt.dialect = dialect.max(3);
    }
    if let Some((by, _)) = opt.sort
        && by != label
        && !schema.fields.iter().any(|field| field.name == by)
    {
        return Err(invalid(format!(
            "SEARCH_PROP_NOT_FOUND Property `{}` not loaded nor in schema",
            String::from_utf8_lossy(by)
        )));
    }
    Ok((opt, filter, knn, label))
}
fn reply_shape(opt: &Options<'_>) -> crate::search_cluster::query::Shape {
    crate::search_cluster::query::Shape {
        no_content: opt.no_content,
        with_scores: opt.with_scores,
        with_payloads: opt.with_payloads,
        with_sortkeys: opt.with_sortkeys,
        expand: opt.expand,
    }
}
#[cfg(feature = "cluster")]
pub(super) fn cluster_plan(
    c: Cursor<'_>,
    v: RespVersion,
    settings: &super::config::Settings,
    schema: &Schema,
) -> io::Result<crate::search_cluster::query::Plan> {
    let (opt, _, knn, label) = prepare(c, v, settings, schema)?;
    opt.skip
        .checked_add(opt.limit.unwrap_or(10))
        .ok_or_else(|| invalid("SEARCH_LIMIT_OVER LIMIT exceeds service limit"))?;
    Ok(crate::search_cluster::query::Plan {
        version: v,
        shape: reply_shape(&opt),
        offset: opt.skip,
        limit: opt.limit.unwrap_or(10),
        max_results: settings.max_search,
        sort_desc: opt.sort.map(|(_, desc)| desc),
        k: knn
            .filter(|vector| vector.range.is_none())
            .map(|vector| vector.count),
        sort_distance: !label.is_empty() && opt.sort.is_some_and(|(by, _)| by == label),
    })
}
#[allow(clippy::too_many_arguments)]
pub(super) fn execute_profile_with_budget(
    db: &impl Engine,
    id: nazo_state::DatabaseId,
    index: &mut SearchIndex,
    c: Cursor<'_>,
    v: RespVersion,
    out: &mut Vec<u8>,
    settings: &super::config::Settings,
    profile: Option<&mut super::profile::Trace>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    execute_mode(db, id, index, c, v, out, settings, profile, None, execution)
}
#[allow(clippy::too_many_arguments)]
pub(super) fn execute_shard(
    db: &impl Engine,
    id: nazo_state::DatabaseId,
    index: &mut SearchIndex,
    c: Cursor<'_>,
    v: RespVersion,
    out: &mut Vec<u8>,
    settings: &super::config::Settings,
    batch: &mut crate::search_cluster::query::Batch,
) -> io::Result<()> {
    execute_mode(
        db,
        id,
        index,
        c,
        v,
        out,
        settings,
        None,
        Some(batch),
        &mut crate::commands::NativeExecution {
            budget: crate::commands::ExecutionBudget::Service,
            sink: None,
        },
    )
}
#[allow(clippy::too_many_arguments)]
fn execute_mode(
    db: &impl Engine,
    id: nazo_state::DatabaseId,
    index: &mut SearchIndex,
    c: Cursor<'_>,
    v: RespVersion,
    out: &mut Vec<u8>,
    settings: &super::config::Settings,
    mut profile: Option<&mut super::profile::Trace>,
    mut shard: Option<&mut crate::search_cluster::query::Batch>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<()> {
    let schema = index.schema();
    let (mut opt, filter, knn, label) = prepare(c, v, settings, schema)?;
    if execution
        .budget
        .reply_items()
        .is_some_and(|items| opt.limit.unwrap_or(10) > items)
    {
        return Err(invalid("ERR command reply exceeds budget"));
    }
    if let Some(timeout) = execution.budget.search_timeout() {
        let limit = std::time::Instant::now() + timeout;
        opt.deadline = Some(opt.deadline.map_or(limit, |d| d.min(limit)));
    }
    let clustered = shard.is_some();
    let k = knn
        .as_ref()
        .filter(|vector| vector.range.is_none())
        .map(|vector| vector.count);
    let sort_key = SortKey::new(opt.sort, &label, schema);
    if let Some(batch) = shard.as_deref_mut() {
        prepare_shard(batch, &mut opt, k, settings.max_search)?;
    }
    let vector_order = knn.is_some();
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Parse arguments", 0);
    }
    let mut timed_out = false;
    let mut query_options = native_options(&opt, settings);
    // The coordinator needs scores to rank shard hits without an explicit SORTBY.
    if clustered && matches!(sort_key, SortKey::None) {
        query_options.scores_requested = true;
    }
    let report = match index.query_with_key_filter(
        &filter,
        knn,
        query_options,
        &opt.filters,
        Some(&opt.params),
        opt.keys.as_ref(),
    ) {
        Ok(report) => report,
        Err(error)
            if error.kind() == io::ErrorKind::TimedOut
                && settings.on_timeout != super::config::TimeoutPolicy::Fail =>
        {
            timed_out = true;
            nazo_state::native::search::QueryResults {
                matches: Vec::new(),
                prefix_expansions_limited: false,
                postings_read: 0,
                rank_by_score: false,
                text_matches: None,
            }
        }
        Err(error) => return Err(error),
    };
    if let Some(trace) = profile.as_deref_mut() {
        trace.index(report.postings_read, report.prefix_expansions_limited);
    }
    let prefix_expansions_limited = report.prefix_expansions_limited;
    let rank_by_score = report.rank_by_score;
    let text_matches = report.text_matches;
    let mut results = report.matches;
    filter_and_score(&mut results, &opt, settings);
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Filter and score", results.len());
    }
    let SortedHits {
        results,
        mut current_sort_values,
    } = sort_hits(
        db,
        id,
        index,
        results,
        &opt,
        sort_key,
        vector_order,
        rank_by_score,
        clustered,
    )?;
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Sort", results.len());
    }
    #[cfg(feature = "lua")]
    if (opt.expand || opt.with_scores || opt.with_payloads || opt.with_sortkeys)
        && (execution.sink.is_some() || execution.budget.reply_limits().is_some())
    {
        let limits = execution
            .budget
            .reply_limits()
            .unwrap_or(crate::commands::ReplyLimits::SERVICE);
        use super::projection::ProjectionPage;
        let LoadedPage {
            hits,
            mut total,
            timed_out,
        } = load_page::<ProjectionPage>(
            db,
            id,
            index,
            results,
            &opt,
            &label,
            v,
            settings,
            text_matches.as_ref(),
            timed_out,
            None,
            || ProjectionPage::data(limits),
        )?;
        let count = hits.len();
        if let Some(trace) = profile.as_deref_mut() {
            trace.mark("Load", total);
        }
        if opt.count == Some(false) || opt.count.is_none() && opt.dialect == 4 {
            total = count;
        }
        let mut page = ProjectionPage::data(limits);
        reply_shape(&opt).header(&mut page, v, count, total);
        for (hit, fields) in hits {
            let sort_value = if current_sort_values.is_empty() {
                None
            } else {
                current_sort_values.remove(&hit.sequence)
            };
            emit_hit(
                &mut page,
                v,
                &hit,
                fields,
                &opt,
                schema,
                sort_key,
                sort_value.as_ref(),
            )?;
        }
        crate::search_cluster::query::Shape::footer(
            &mut page,
            v,
            total,
            prefix_expansions_limited,
            timed_out,
        );
        let mut page = Some(page.finish()?);
        let read = crate::engine::ReadReply::SearchProjection(&mut page);
        if let Some(trace) = profile.as_deref_mut() {
            trace.mark("Project", count);
            return super::profile::emit_projected(trace, false, v, out, read, execution);
        }
        if let Some(emit) = execution.sink.as_deref_mut() {
            emit(out, read);
        } else {
            read.append(out, v);
        }
        return Ok(());
    }
    #[cfg(feature = "lua")]
    let mut direct_fields = (!opt.no_content
        && (execution.sink.is_some() || execution.budget.reply_limits().is_some()))
    .then(crate::engine::SearchFields::default);
    #[cfg(feature = "lua")]
    let limits = execution
        .budget
        .reply_limits()
        .unwrap_or(crate::commands::ReplyLimits::SERVICE);
    let LoadedPage {
        hits,
        mut total,
        timed_out,
    } = load_page::<Vec<u8>>(
        db,
        id,
        index,
        results,
        &opt,
        &label,
        v,
        settings,
        text_matches.as_ref(),
        timed_out,
        #[cfg(feature = "lua")]
        direct_fields.as_mut().map(|page| (page, limits)),
        Vec::new,
    )?;
    if let Some(trace) = profile.as_deref_mut() {
        trace.mark("Load", total);
    }
    let count = hits.len();
    if opt.count == Some(false) || opt.count.is_none() && opt.dialect == 4 {
        total = count;
    }
    if let Some(batch) = shard.as_deref_mut() {
        // WITHOUTCOUNT contributes the bounded candidate count from each shard.
        batch.total = total;
        batch.prefix_limited = prefix_expansions_limited;
        batch.timed_out = timed_out;
    }
    #[cfg(feature = "lua")]
    if let Some(page) = direct_fields.as_mut() {
        page.meta = crate::engine::SearchPageMeta {
            total: total as i64,
            expand: false,
            prefix_limited: prefix_expansions_limited,
            timed_out,
        };
        page.wire_bound(v, limits)
            .ok_or_else(|| invalid("ERR search reply exceeds budget"))?;
        let read = crate::engine::ReadReply::SearchFields(page);
        if let Some(trace) = profile.as_deref_mut() {
            trace.mark("Project", count);
            return super::profile::emit_projected(trace, false, v, out, read, execution);
        }
        if let Some(emit) = execution.sink.as_deref_mut() {
            emit(out, read);
        } else {
            read.append(out, v);
        }
        return Ok(());
    }
    #[cfg(feature = "lua")]
    if opt.no_content && (execution.sink.is_some() || execution.budget.reply_limits().is_some()) {
        let meta = crate::engine::SearchPageMeta {
            total: total as i64,
            expand: opt.expand,
            prefix_limited: prefix_expansions_limited,
            timed_out,
        };
        crate::engine::SearchIds::bound_names(
            meta,
            hits.iter().map(|(hit, _)| hit.name),
            v,
            limits,
        )
        .ok_or_else(|| invalid("ERR search reply exceeds budget"))?;
        let names: smallvec::SmallVec<[&[u8]; 16]> = hits.iter().map(|(hit, _)| hit.name).collect();
        let page = crate::engine::SearchIds {
            meta,
            names: &names,
        };
        let read = crate::engine::ReadReply::SearchIds(&page);
        if let Some(trace) = profile.as_deref_mut() {
            trace.mark("Project", count);
            return super::profile::emit_projected(trace, false, v, out, read, execution);
        }
        if let Some(emit) = execution.sink.as_deref_mut() {
            emit(out, read);
        } else {
            read.append(out, v);
        }
        return Ok(());
    }
    reply_shape(&opt).header(out, v, count, total);
    for (hit, fields) in hits {
        let sort_value = if current_sort_values.is_empty() {
            None
        } else {
            current_sort_values.remove(&hit.sequence)
        };
        #[cfg(feature = "cluster")]
        let row_start = out.len();
        emit_hit(
            out,
            v,
            &hit,
            fields,
            &opt,
            schema,
            sort_key,
            sort_value.as_ref(),
        )?;
        #[cfg(feature = "cluster")]
        if let Some(batch) = shard.as_deref_mut() {
            let sort_distance = matches!(sort_key, SortKey::Distance { .. });
            if k.is_some() && !sort_distance {
                batch.distances.push(
                    hit.distance
                        .ok_or_else(|| invalid("ERR missing Search neighbour distance"))?,
                );
            }
            batch.hits.push(crate::search_cluster::query::Hit {
                name: hit.name.to_vec(),
                score: hit.score,
                sort: if sort_distance {
                    hit.distance.map(super::expression::Value::Number)
                } else {
                    sort_value.flatten()
                },
                body: row_start..out.len(),
            });
        }
    }
    crate::search_cluster::query::Shape::footer(
        out,
        v,
        total,
        prefix_expansions_limited,
        timed_out,
    );
    if let Some(trace) = profile {
        trace.mark("Serialize", count);
    }
    Ok(())
}

fn prepare_shard(
    batch: &mut crate::search_cluster::query::Batch,
    opt: &mut Options<'_>,
    k: Option<usize>,
    max_search: usize,
) -> io::Result<()> {
    let page = opt
        .skip
        .checked_add(opt.limit.unwrap_or(10))
        .ok_or_else(|| invalid("SEARCH_LIMIT_OVER LIMIT exceeds service limit"))?;
    // A shard must not discard a possible global neighbour by applying
    // the user's score/field page first. A zero page still runs the native
    // query, including vector validation and range counting.
    let limit = if page == 0 { 0 } else { k.unwrap_or(page) };
    opt.skip = 0;
    opt.limit = Some(limit.min(max_search));
    if let Some(deadline) = batch.deadline {
        opt.deadline = Some(opt.deadline.map_or(deadline, |query| query.min(deadline)));
    }
    #[cfg(feature = "cluster")]
    {
        batch.hits.clear();
        batch.distances.clear();
    }
    batch.total = 0;
    Ok(())
}

fn filter_and_score(
    results: &mut Vec<SearchMatch<'_>>,
    opt: &Options<'_>,
    settings: &super::config::Settings,
) {
    let scorer = opt.scorer;
    apply_scorer(results, scorer, settings);
    if scorer.mode == ScoreMode::Hamming {
        for hit in results {
            let matching = hit
                .payload
                .zip(opt.payload)
                .filter(|(document, query)| !document.is_empty() && document.len() == query.len());
            let description = if let Some((document, query)) = matching {
                let bits: usize = document
                    .iter()
                    .zip(query)
                    .map(|(a, b)| (a ^ b).count_ones() as usize)
                    .sum();
                hit.score = 1. / (bits as f64 + 1.);
                opt.explain_scores.then(|| {
                    format!("String length is {}. Bit count is {bits}. Result is (1 / count + 1) = {:.2}", document.len(), hit.score)
                })
            } else {
                opt.explain_scores
                    .then(|| "Payloads provided to scorer vary in length".to_owned())
            };
            hit.explanation =
                description.map(|description| nazo_state::native::search::ScoreExplanation {
                    description,
                    children: Vec::new(),
                });
        }
    }
}

#[derive(Clone, Copy)]
enum SortKey<'a> {
    None,
    Distance {
        desc: bool,
    },
    Field {
        desc: bool,
        name: &'a [u8],
        retained: bool,
        prefix: u8,
    },
}

impl<'a> SortKey<'a> {
    fn new(sort: Option<(&'a [u8], bool)>, label: &[u8], schema: &Schema) -> Self {
        let Some((name, desc)) = sort else {
            return Self::None;
        };
        if !label.is_empty() && name == label {
            return Self::Distance { desc };
        }
        let field = schema.fields.iter().find(|field| field.name == name);
        Self::Field {
            name,
            desc,
            retained: field.is_some_and(|field| field.options.sortable),
            prefix: if field.is_some_and(|field| matches!(field.kind, FieldKind::Numeric)) {
                b'#'
            } else {
                b'$'
            },
        }
    }

    fn render(
        self,
        hit: &SearchMatch<'_>,
        schema: &Schema,
        dialect: u8,
        cached: Option<&Option<super::expression::Value<'_>>>,
    ) -> io::Result<Option<Vec<u8>>> {
        let (name, retained, prefix) = match self {
            Self::None => return Ok(None),
            Self::Distance { .. } => {
                return Ok(hit
                    .distance
                    .map(|value| format!("#{}", score(value)).into_bytes()));
            }
            Self::Field {
                name,
                retained,
                prefix,
                ..
            } => (name, retained, prefix),
        };
        let projected;
        let value = match cached {
            // Retained JSON may project differently under the fixed reply dialect.
            Some(value) if !retained || schema.source != DocumentKind::Json || dialect >= 3 => {
                value.as_ref()
            }
            _ => {
                projected = hit.project_expression(schema, name, 3, true)?;
                projected.as_ref()
            }
        };
        let Some(bytes) = value.and_then(super::expression::Value::output_ref) else {
            return Ok(None);
        };
        let mut key = Vec::with_capacity(1 + bytes.len());
        key.push(prefix);
        key.extend_from_slice(&bytes);
        Ok(Some(key))
    }
}

struct SortedHits<'a> {
    results: Vec<SearchMatch<'a>>,
    current_sort_values: BTreeMap<u64, Option<super::expression::Value<'static>>>,
}

#[allow(clippy::too_many_arguments)]
fn sort_hits<'a>(
    db: &impl Engine,
    id: nazo_state::DatabaseId,
    index: &SearchIndex,
    mut results: Vec<SearchMatch<'a>>,
    opt: &Options<'_>,
    sort_key: SortKey<'_>,
    vector_order: bool,
    rank_by_score: bool,
    clustered: bool,
) -> io::Result<SortedHits<'a>> {
    let schema = index.schema();
    let mut current_sort_values = BTreeMap::new();
    match sort_key {
        SortKey::None => {
            if vector_order {
                results.sort_by(|a, b| {
                    b.score
                        .total_cmp(&a.score)
                        .then(a.sequence.cmp(&b.sequence))
                });
            } else if rank_by_score {
                results.sort_by(|a, b| b.score.total_cmp(&a.score));
            }
        }

        SortKey::Distance { desc } => {
            if desc {
                results.reverse();
            }
        }
        SortKey::Field {
            name: by,
            desc,
            retained,
            ..
        } => {
            let mut keyed = results
                .into_iter()
                .map(|doc| {
                    let field = if retained {
                        doc.project_expression(schema, by, opt.dialect, true)?
                            .map(super::expression::Value::into_owned)
                    } else {
                        super::loader::project(db, id, schema, &doc, by, opt.dialect)?
                    };
                    Ok((field, doc))
                })
                .collect::<io::Result<Vec<_>>>()?;
            let mut sort_error = None;
            keyed.sort_by(|(a, left), (b, right)| {
                if a.is_none() != b.is_none() {
                    return a.is_none().cmp(&b.is_none());
                }
                let (Some(a), Some(b)) = (a, b) else {
                    let tie = left.sequence.cmp(&right.sequence);
                    return if desc { tie.reverse() } else { tie };
                };
                let cmp = a.sort_compare(b).unwrap_or_else(|error| {
                    sort_error.get_or_insert(error);
                    std::cmp::Ordering::Equal
                });
                let cmp = cmp.then_with(|| left.sequence.cmp(&right.sequence));
                if desc { cmp.reverse() } else { cmp }
            });
            if let Some(error) = sort_error {
                return Err(error);
            }
            results = keyed
                .into_iter()
                .map(|(value, doc)| {
                    if clustered || opt.with_sortkeys && !retained {
                        current_sort_values.insert(doc.sequence, value);
                    }
                    doc
                })
                .collect();
        }
    }
    Ok(SortedHits {
        results,
        current_sort_values,
    })
}

struct LoadedPage<'a, P> {
    hits: Vec<(SearchMatch<'a>, Option<P>)>,
    total: usize,
    timed_out: bool,
}

#[allow(clippy::too_many_arguments)]
fn load_page<'a, P: Sink>(
    db: &impl Engine,
    id: nazo_state::DatabaseId,
    index: &SearchIndex,
    results: Vec<SearchMatch<'a>>,
    opt: &Options<'_>,
    label: &[u8],
    v: RespVersion,
    settings: &super::config::Settings,
    text_matches: Option<&nazo_state::native::search::TextMatches>,
    mut timed_out: bool,
    #[cfg(feature = "lua")] mut direct_fields: Option<(
        &mut crate::engine::SearchFields,
        crate::commands::ReplyLimits,
    )>,
    make_page: impl Fn() -> P,
) -> io::Result<LoadedPage<'a, P>> {
    let schema = index.schema();
    let limit = opt.limit.unwrap_or(10);
    let mut hits = Vec::with_capacity(
        results
            .len()
            .min(limit)
            .min(settings.max_search.saturating_sub(opt.skip)),
    );
    let mut total = 0;
    let mut prepared_bytes = 0usize;
    for hit in results {
        if opt
            .deadline
            .is_some_and(|deadline| std::time::Instant::now() >= deadline)
        {
            if settings.on_timeout == super::config::TimeoutPolicy::Fail {
                return Err(invalid("SEARCH_TIMEOUT Timeout limit was reached"));
            }
            timed_out = true;
            break;
        }
        let selected = total >= opt.skip && total < settings.max_search && hits.len() < limit;
        let fields = if opt.no_content {
            None
        } else if !selected {
            if !super::loader::available(db, id, schema.source, &hit)? {
                continue;
            }
            None
        } else {
            let Some(fields) = super::loader::load(db, id, schema.source, &hit)? else {
                continue;
            };
            #[cfg(feature = "lua")]
            if let Some((page, limits)) = direct_fields.as_mut() {
                let loaded = hit.with_fields(&fields);
                let result = project_fields(
                    &loaded,
                    &hit,
                    schema,
                    label,
                    opt,
                    index,
                    text_matches,
                    limits.frame_bytes,
                )
                .and_then(|values| {
                    page.push(
                        hit.name,
                        values.iter().map(|(key, value)| (*key, value.as_bytes())),
                        v,
                        *limits,
                    )
                });
                match result {
                    Ok(()) => {
                        hits.push((hit, None));
                        total += 1;
                        continue;
                    }
                    Err(error)
                        if error.kind() == io::ErrorKind::TimedOut
                            && settings.on_timeout != super::config::TimeoutPolicy::Fail =>
                    {
                        timed_out = true;
                        break;
                    }
                    Err(error) => return Err(error),
                }
            }
            let mut rendered = make_page();
            let result = emit_fields(
                &mut rendered,
                v,
                &hit.with_fields(&fields),
                &hit,
                schema,
                label,
                opt,
                index,
                text_matches,
            );
            match result {
                Ok(()) => {
                    prepared_bytes = prepared_bytes.saturating_add(rendered.size());
                    if prepared_bytes > rendered.limit() {
                        return Err(invalid("ERR search reply exceeds service limit"));
                    }
                    Some(rendered)
                }
                Err(error)
                    if error.kind() == io::ErrorKind::TimedOut
                        && settings.on_timeout != super::config::TimeoutPolicy::Fail =>
                {
                    timed_out = true;
                    break;
                }
                Err(error) => return Err(error),
            }
        };
        if selected {
            hits.push((hit, fields));
        }
        total += 1;
    }
    Ok(LoadedPage {
        hits,
        total,
        timed_out,
    })
}

#[allow(clippy::too_many_arguments)]
fn emit_hit<P: Sink>(
    out: &mut P,
    v: RespVersion,
    hit: &SearchMatch<'_>,
    fields: Option<P>,
    opt: &Options<'_>,
    schema: &Schema,
    sort_key: SortKey<'_>,
    sort_value: Option<&Option<super::expression::Value<'_>>>,
) -> io::Result<()> {
    let modern = v == RespVersion::Resp3;
    if modern {
        out.aggregate(
            b'%',
            (if opt.no_content { 2 } else { 3 })
                + usize::from(opt.with_scores)
                + usize::from(opt.with_payloads)
                + usize::from(opt.with_sortkeys),
        );
        out.text(b'+', b"id");
    }
    if out.size().saturating_add(hit.name.len()) > out.limit() {
        return Err(invalid("ERR search reply exceeds service limit"));
    }
    out.text(b'$', hit.name);
    if opt.with_scores {
        let score = if hit.score.is_nan() {
            "nan".to_owned()
        } else {
            hit.score.to_string()
        };
        if modern {
            out.text(b'+', b"score");
        }
        if opt.explain_scores {
            out.aggregate(b'*', 2);
        }
        if modern {
            out.text(b',', score.as_bytes());
        } else {
            out.text(b'$', score.as_bytes());
        }
        if opt.explain_scores {
            if let Some(explanation) = &hit.explanation {
                emit_score_explanation(out, explanation)?;
            } else {
                out.text(b'+', b"Irrelevant token -> score is 0");
            }
        }
    }
    if opt.with_payloads {
        if modern {
            out.text(b'+', b"payload");
        }
        if let Some(payload) = hit.payload {
            out.text(b'$', payload);
        } else {
            out.null(v);
        }
    }
    if opt.with_sortkeys {
        if modern {
            out.text(b'+', b"sortkey");
        }
        if let Some(rendered) = &sort_key.render(hit, schema, opt.dialect, sort_value)? {
            out.text(b'$', rendered);
        } else {
            out.null(v);
        }
    }
    if let Some(fields) = fields {
        if out.size().saturating_add(fields.size()) > out.limit() {
            return Err(invalid("ERR search reply exceeds service limit"));
        }
        out.combine(fields);
    }
    if modern {
        out.text(b'+', b"values");
        out.aggregate(b'*', 0);
    }
    Ok(())
}

pub(super) fn emit_warnings(out: &mut Vec<u8>, prefix_expansions_limited: bool) {
    emit_query_warnings(out, prefix_expansions_limited, false)
}
fn emit_query_warnings(out: &mut Vec<u8>, prefix_expansions_limited: bool, timed_out: bool) {
    header(
        out,
        b'*',
        usize::from(prefix_expansions_limited) + usize::from(timed_out),
    );
    if timed_out {
        out.extend_from_slice(b"+Timeout limit was reached\r\n");
    }
    if prefix_expansions_limited {
        out.extend_from_slice(b"+Max prefix expansions limit was reached\r\n");
    }
}

fn emit_score_explanation(
    out: &mut impl Sink,
    explanation: &nazo_state::native::search::ScoreExplanation,
) -> io::Result<()> {
    if out
        .size()
        .saturating_add(explanation.description.len())
        .saturating_add(32)
        > out.limit()
    {
        return Err(invalid("ERR search reply exceeds service limit"));
    }
    if !explanation.children.is_empty() {
        out.aggregate(b'*', 2);
    }
    out.text(b'+', explanation.description.as_bytes());
    if !explanation.children.is_empty() {
        out.aggregate(b'*', explanation.children.len());
        for child in &explanation.children {
            emit_score_explanation(out, child)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/search/query_options.rs"]
mod query_options_tests;
