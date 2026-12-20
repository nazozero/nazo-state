//! Typed aggregate reducers. The input rows remain borrowed; only selected
//! outputs and bounded statistical summaries acquire their own allocations.
use super::{Row, Value, charge, invalid};
use std::{
    borrow::Cow,
    cmp::Ordering,
    collections::{BTreeSet, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    io,
};

#[derive(Clone, Copy)]
enum Scalar {
    Sum,
    Min,
    Max,
    Average,
    Deviation,
    Distinct,
    Distinctish,
    Hll,
    HllSum,
    List,
}
enum Operation<'a> {
    Count,
    #[cfg(feature = "cluster")]
    DistributedSum {
        key: &'a [u8],
        average: bool,
    },
    Scalar(Scalar, &'a [u8]),
    First(&'a [u8], Option<(&'a [u8], bool)>),
    Quantile(&'a [u8], f64, usize),
    Sample(&'a [u8], usize),
    Collect {
        fields: Option<Vec<&'a [u8]>>,
        sort: Vec<(&'a [u8], bool)>,
        offset: usize,
        count: usize,
        distinct: bool,
    },
}
pub(in crate::search) struct Reducer<'a> {
    operation: Operation<'a>,
    pub(super) alias: Vec<u8>,
}

fn text(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw).into_owned()
}
fn key<'a>(args: &[&'a [u8]], at: usize, op: &[u8]) -> io::Result<&'a [u8]> {
    args.get(at)
        .map(|value| value.strip_prefix(b"@").unwrap_or(value))
        .ok_or_else(|| {
            invalid(format!(
                "SEARCH_PARSE_ARGS Missing arguments for {}",
                text(op)
            ))
        })
}
fn unrecognized(op: &[u8], args: &[&[u8]], at: usize) -> io::Error {
    invalid(format!(
        "SEARCH_ARG_UNRECOGNIZED Unknown argument `{}` at position {at} for {}",
        text(args[at]),
        text(op)
    ))
}
fn unsigned(raw: Option<&&[u8]>, name: &str) -> io::Result<usize> {
    let prefix = format!("SEARCH_PARSE_ARGS Bad arguments for {name}: ");
    let raw =
        raw.ok_or_else(|| invalid(format!("{prefix}Expected an argument, but none provided")))?;
    let string = std::str::from_utf8(raw).unwrap_or("");
    if string.starts_with('-') {
        return Err(invalid(format!(
            "{prefix}Value is outside acceptable bounds"
        )));
    }
    string.parse::<u32>().map(|n| n as usize).map_err(|_| {
        invalid(format!(
            "{prefix}Could not convert argument to expected type"
        ))
    })
}
impl<'a> Reducer<'a> {
    pub(super) fn parse(op: &'a [u8], args: &[&'a [u8]]) -> io::Result<Self> {
        let upper = op.to_ascii_uppercase();
        let operation = match upper.as_slice() {
            b"COUNT" => {
                if !args.is_empty() {
                    return Err(invalid("SEARCH_ATTR_BAD Count accepts 0 values only"));
                }
                Operation::Count
            }
            b"SUM" | b"MIN" | b"MAX" | b"AVG" | b"STDDEV" | b"COUNT_DISTINCT"
            | b"COUNT_DISTINCTISH" | b"HLL" | b"HLL_SUM" | b"TOLIST" => {
                let kind = match upper.as_slice() {
                    b"SUM" => Scalar::Sum,
                    b"MIN" => Scalar::Min,
                    b"MAX" => Scalar::Max,
                    b"AVG" => Scalar::Average,
                    b"STDDEV" => Scalar::Deviation,
                    b"COUNT_DISTINCT" => Scalar::Distinct,
                    b"COUNT_DISTINCTISH" => Scalar::Distinctish,
                    b"HLL" => Scalar::Hll,
                    b"HLL_SUM" => Scalar::HllSum,
                    _ => Scalar::List,
                };
                Operation::Scalar(kind, key(args, 0, op)?)
            }
            b"FIRST_VALUE" => {
                let field = key(args, 0, op)?;
                let mut by = None;
                let mut at = 1;
                if args.get(at).is_some_and(|v| v.eq_ignore_ascii_case(b"BY")) {
                    let field = key(args, 2, op)?;
                    at = 3;
                    let descending = args
                        .get(at)
                        .is_some_and(|v| v.eq_ignore_ascii_case(b"DESC"));
                    if descending || args.get(at).is_some_and(|v| v.eq_ignore_ascii_case(b"ASC")) {
                        at += 1;
                    }
                    by = Some((field, descending));
                }
                if at != args.len() {
                    return Err(unrecognized(op, args, at));
                }
                Operation::First(field, by)
            }
            b"QUANTILE" => {
                let field = key(args, 0, op)?;
                let p = args.get(1)
                    .and_then(|value| std::str::from_utf8(value).ok())
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| !value.is_nan())
                    .ok_or_else(|| invalid(format!(
                        "SEARCH_PARSE_ARGS Bad arguments for {}: Could not convert argument to expected type", text(op)
                    )))?;
                if !(0.0..=1.0).contains(&p) {
                    return Err(invalid(
                        "SEARCH_PARSE_ARGS Percentage must be between 0.0 and 1.0",
                    ));
                }
                let resolution = if args.len() > 2 {
                    let n = unsigned(args.get(2), "<resolution>")?;
                    if !(1..=1000).contains(&n) {
                        return Err(invalid("SEARCH_PARSE_ARGS Invalid resolution"));
                    }
                    n
                } else {
                    500
                };
                if args.len() > 3 {
                    return Err(unrecognized(op, args, 3));
                }
                Operation::Quantile(field, p, resolution)
            }
            b"RANDOM_SAMPLE" => {
                let field = key(args, 0, op)?;
                let n = unsigned(args.get(1), "<sample size>")?;
                if n > 1000 {
                    return Err(invalid("SEARCH_PARSE_ARGS Sample size too large"));
                }
                Operation::Sample(field, n)
            }
            b"COLLECT" => collect_options(args)?,
            _ => {
                return Err(invalid(format!(
                    "SEARCH_REDUCER_NOT_FOUND No such reducer: {}",
                    text(op)
                )));
            }
        };
        let mut alias = b"__generated_alias".to_vec();
        alias.extend(op.to_ascii_lowercase());
        for (index, arg) in args.iter().enumerate() {
            if index != 0 {
                alias.push(b',');
            }
            alias.extend(arg.strip_prefix(b"@").unwrap_or(arg).to_ascii_lowercase());
        }
        Ok(Self { operation, alias })
    }
    #[cfg(feature = "cluster")]
    pub(super) fn prepare_distributed(reducers: &mut [Self]) -> io::Result<()> {
        if !reducers.iter().all(|r| {
            matches!(
                r.operation,
                Operation::Count
                    | Operation::Scalar(
                        Scalar::Sum
                            | Scalar::Min
                            | Scalar::Max
                            | Scalar::Average
                            | Scalar::Deviation
                            | Scalar::Distinctish
                            | Scalar::List,
                        _
                    )
                    | Operation::Quantile(..)
            )
        }) {
            return Ok(());
        }
        let mut avg = None;
        for (i, reducer) in reducers.iter().enumerate() {
            if matches!(reducer.operation, Operation::Scalar(Scalar::Average, _))
                && avg.replace(i).is_some()
            {
                return Err(invalid(
                    "SEARCH_FIELD_DUP Property `__generated_aliassum__generated_aliascount` specified more than once",
                ));
            }
        }
        for reducer in reducers.iter_mut() {
            if let Operation::Scalar(kind @ (Scalar::Average | Scalar::Sum), key) =
                reducer.operation
            {
                reducer.operation = Operation::DistributedSum {
                    key,
                    average: matches!(kind, Scalar::Average),
                };
            }
        }
        if let Some(pos) = avg {
            reducers[pos..].rotate_left(1);
        }
        Ok(())
    }
    pub(super) fn keys(&self) -> Vec<&'a [u8]> {
        match &self.operation {
            Operation::Count => Vec::new(),
            #[cfg(feature = "cluster")]
            Operation::DistributedSum { key, .. } => vec![key],
            Operation::Scalar(_, key)
            | Operation::Quantile(key, _, _)
            | Operation::Sample(key, _) => vec![key],
            Operation::First(key, by) => std::iter::once(*key)
                .chain(by.map(|(key, _)| key))
                .collect(),
            Operation::Collect { fields, sort, .. } => fields
                .iter()
                .flatten()
                .copied()
                .chain(sort.iter().map(|(key, _)| *key))
                .collect(),
        }
    }
    pub(super) fn apply(&self, rows: &[Row<'_>], budget: &mut usize) -> io::Result<Value<'static>> {
        Ok(match &self.operation {
            Operation::Count => Value::Number(rows.len() as f64),
            #[cfg(feature = "cluster")]
            Operation::DistributedSum { key, average } => {
                // Before a global ordering stage, each group's rows remain
                // contiguous per shard. An empty local sum is NaN. The
                // denominator for a distributed average counts whole rows.
                let mut total = 0.;
                for shard in rows.chunk_by(|a, b| {
                    matches!((a.source,b.source),
                    (super::Source::Remote(x),super::Source::Remote(y)) if x==y)
                }) {
                    let mut values = shard.iter().filter_map(|r| r.get(key)?.number());
                    total += values
                        .next()
                        .map_or(f64::NAN, |first| values.fold(first, |a, b| a + b));
                }
                Value::Number(if *average {
                    total / rows.len() as f64
                } else {
                    total
                })
            }
            Operation::Scalar(kind, key) => scalar(*kind, key, rows, budget)?,
            Operation::First(key, by) => {
                let mut chosen = rows.first();
                if let Some((sort, descending)) = by {
                    for row in rows.iter().skip(1) {
                        if compare(
                            row.get(sort),
                            chosen.and_then(|row| row.get(sort)),
                            *descending,
                        )
                        .is_lt()
                        {
                            chosen = Some(row);
                        }
                    }
                }
                chosen
                    .and_then(|row| row.get(key))
                    .map_or(Value::Missing, |v| v.borrowed().into_owned())
            }
            Operation::Quantile(key, p, resolution) => {
                let mut samples = Quantiles::new(*resolution, budget)?;
                for value in rows.iter().filter_map(|row| row.get(key)) {
                    match value {
                        Value::Array(values) => {
                            for number in values.iter().filter_map(Value::number) {
                                samples.add(number, budget)?;
                            }
                        }
                        value => {
                            if let Some(number) = value.number() {
                                samples.add(number, budget)?;
                            }
                        }
                    }
                }
                let result = samples.query(*p, budget)?;
                *budget = budget.saturating_sub(samples.allocated);
                Value::Number(result)
            }
            Operation::Sample(key, count) => {
                let mut selected = Vec::with_capacity(*count);
                let mut random = None;
                for (seen, value) in rows.iter().filter_map(|row| row.get(key)).enumerate() {
                    if selected.len() < *count {
                        charge(budget, value.size() + 32)?;
                        selected.push(value.borrowed().into_owned());
                    } else if *count != 0 {
                        if random.is_none() {
                            random = Some(Random::new()?);
                        }
                        let at = random.as_mut().unwrap().below(seen + 1);
                        if at < *count {
                            *budget = budget.saturating_sub(selected[at].size() + 32);
                            charge(budget, value.size() + 32)?;
                            selected[at] = value.borrowed().into_owned();
                        }
                    }
                }
                Value::Array(selected)
            }
            Operation::Collect {
                fields,
                sort,
                offset,
                count,
                distinct,
            } => {
                charge(
                    budget,
                    rows.len().saturating_mul(std::mem::size_of::<&Row<'_>>()),
                )?;
                let mut order: Vec<_> = rows.iter().collect();
                if !sort.is_empty() {
                    order.sort_by(|a, b| {
                        sort.iter()
                            .map(|(key, desc)| compare(a.get(key), b.get(key), *desc))
                            .find(|order| !order.is_eq())
                            .unwrap_or(Ordering::Equal)
                    });
                }
                let mut seen = BTreeSet::new();
                let mut selected = Vec::new();
                let mut skipped = 0;
                for row in order {
                    if selected.len() == *count {
                        break;
                    }
                    if !distinct && skipped < *offset {
                        skipped += 1;
                        continue;
                    }
                    let names: Vec<_> = fields.as_ref().map_or_else(
                        || row.visible.iter().map(Vec::as_slice).collect(),
                        Clone::clone,
                    );
                    let mut values = Vec::new();
                    for key in names {
                        if values.iter().any(|(name, _)| name == key) {
                            continue;
                        }
                        if let Some(value) = row.get(key) {
                            values.push((key.to_vec(), value.borrowed()));
                        }
                    }
                    let result = Value::Map(values);
                    if *distinct {
                        let key = identity(&result);
                        if seen.contains(&key) {
                            continue;
                        }
                        charge(budget, key.len() + 48)?;
                        seen.insert(key);
                    }
                    if skipped < *offset {
                        skipped += 1;
                        continue;
                    }
                    charge(budget, result.size() + 32)?;
                    selected.push(result.into_owned());
                }
                Value::Array(selected)
            }
        })
    }
}

fn compare(a: Option<&Value<'_>>, b: Option<&Value<'_>>, descending: bool) -> Ordering {
    let a = a.filter(|v| !matches!(v, Value::Null | Value::Missing));
    let b = b.filter(|v| !matches!(v, Value::Null | Value::Missing));
    if a.is_none() || b.is_none() {
        return a.is_none().cmp(&b.is_none());
    }
    let order = a.unwrap().compare(b.unwrap()).unwrap_or(Ordering::Equal);
    if descending { order.reverse() } else { order }
}

fn collect_options<'a>(args: &[&'a [u8]]) -> io::Result<Operation<'a>> {
    const PREFIX: &str = "SEARCH_PARSE_ARGS Bad arguments for COLLECT: ";
    if !args
        .first()
        .is_some_and(|v| v.eq_ignore_ascii_case(b"FIELDS"))
    {
        return Err(invalid(format!(
            "{PREFIX}FIELDS: Required positional argument missing or out of order"
        )));
    }
    let first = args.get(1).ok_or_else(|| {
        invalid(format!(
            "{PREFIX}FIELDS: Expected an argument, but none provided"
        ))
    })?;
    let strict = |key: &'a [u8]| {
        key.strip_prefix(b"@").ok_or_else(|| {
            invalid(format!(
                "SEARCH_PARSE_ARGS Missing prefix: name requires '@' prefix ({})",
                text(key)
            ))
        })
    };
    let mut at = 2;
    let fields = if *first == b"*" {
        None
    } else {
        let n = std::str::from_utf8(first)
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .ok_or_else(|| {
                invalid("SEARCH_PARSE_ARGS Expected number of fields or `*` after FIELDS")
            })?;
        if !(1..=1025).contains(&n) {
            return Err(invalid(
                "SEARCH_LIMIT_OVER FIELDS count must be in [1, 1025]",
            ));
        }
        let n = n as usize;
        let values = args.get(at..at+n).ok_or_else(|| invalid(
            "SEARCH_PARSE_ARGS Not enough arguments were provided based on argument count for FIELDS"
        ))?;
        at += n;
        let mut fields = Vec::with_capacity(n);
        for &field in values {
            fields.push(match field {
                [b'@', name @ ..] => name,
                [b'$', ..] => field,
                _ => return Err(invalid(format!(
                    "SEARCH_PARSE_ARGS Missing prefix: name requires '@' prefix, JSON path require '$' prefix, got: {} in FIELDS",
                    text(field)
                ))),
            });
        }
        Some(fields)
    };
    let (mut sort, mut offset, mut count, mut distinct) = (Vec::new(), 0, usize::MAX, false);
    let mut options = BTreeSet::new();
    while at < args.len() {
        let name = args[at].to_ascii_uppercase();
        if !options.insert(name.clone()) {
            return Err(invalid(format!(
                "{PREFIX}{}: Argument specified multiple times",
                text(&name)
            )));
        }
        at += 1;
        match name.as_slice() {
            b"DISTINCT" => distinct = true,
            b"SORTBY" => {
                if at == args.len() {
                    return Err(invalid(format!(
                        "{PREFIX}SORTBY: Failed to parse the argument count"
                    )));
                }
                let n = args
                    .get(at)
                    .and_then(|v| std::str::from_utf8(v).ok())
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|n| (1..=64).contains(n))
                    .ok_or_else(|| invalid(format!("{PREFIX}SORTBY: Invalid argument count")))?;
                at += 1;
                let end = at.checked_add(n).filter(|end| *end <= args.len())
                    .ok_or_else(|| invalid(format!("{PREFIX}SORTBY: Not enough arguments were provided based on argument count")))?;
                while at < end {
                    let key = strict(args[at])?;
                    at += 1;
                    let desc = at < end && args[at].eq_ignore_ascii_case(b"DESC");
                    if desc || at < end && args[at].eq_ignore_ascii_case(b"ASC") {
                        at += 1;
                    }
                    sort.push((key, desc));
                }
                if sort.len() > 32 {
                    return Err(invalid(
                        "SEARCH_LIMIT_OVER SORTBY exceeds maximum of 32 fields",
                    ));
                }
            }
            b"LIMIT" => {
                if args.len() - at < 2 {
                    return Err(invalid(format!(
                        "{PREFIX}LIMIT: Not enough arguments were provided"
                    )));
                }
                offset = args
                    .get(at)
                    .and_then(|v| std::str::from_utf8(v).ok())
                    .and_then(|v| v.parse::<usize>().ok())
                    .ok_or_else(|| {
                        invalid("SEARCH_PARSE_ARGS LIMIT offset must be a non-negative integer")
                    })?;
                count = args
                    .get(at + 1)
                    .and_then(|v| std::str::from_utf8(v).ok())
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|n| *n != 0)
                    .ok_or_else(|| {
                        invalid("SEARCH_PARSE_ARGS LIMIT count must be a positive integer")
                    })?;
                at += 2;
                if offset
                    .checked_add(count)
                    .is_none_or(|n| n > i64::MAX as usize)
                {
                    return Err(invalid(
                        "SEARCH_PARSE_ARGS Invalid LIMIT offset + count value",
                    ));
                }
            }
            b"FIELDS" => {
                return Err(invalid(format!(
                    "{PREFIX}{}: Unknown argument",
                    text(args.get(at).copied().unwrap_or(b"FIELDS"))
                )));
            }
            _ => {
                return Err(invalid(format!(
                    "{PREFIX}{}: Unknown argument",
                    text(args[at - 1])
                )));
            }
        }
    }
    Ok(Operation::Collect {
        fields,
        sort,
        offset,
        count,
        distinct,
    })
}

pub(super) fn identity(value: &Value<'_>) -> Vec<u8> {
    fn add(value: &Value<'_>, out: &mut Vec<u8>) {
        match value {
            Value::Dual(value) => add(&value.value, out),
            Value::Null | Value::Missing => out.push(0),
            Value::Number(n) => {
                out.push(1);
                out.extend(n.to_bits().to_le_bytes());
            }
            Value::Bytes(bytes) => {
                out.push(2);
                out.extend((bytes.len() as u64).to_le_bytes());
                out.extend(bytes.as_ref());
            }
            Value::Array(values) => {
                out.push(3);
                out.extend((values.len() as u64).to_le_bytes());
                for v in values {
                    add(v, out);
                }
            }
            Value::Map(values) => {
                out.push(4);
                out.extend((values.len() as u64).to_le_bytes());
                for (k, v) in values {
                    out.extend((k.len() as u64).to_le_bytes());
                    out.extend(k);
                    add(v, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    add(value, &mut out);
    out
}

fn scalar(
    kind: Scalar,
    key: &[u8],
    rows: &[Row<'_>],
    budget: &mut usize,
) -> io::Result<Value<'static>> {
    let values = || rows.iter().filter_map(|row| row.get(key));
    if matches!(kind, Scalar::Distinct | Scalar::List) {
        let mut seen = BTreeSet::new();
        let mut list = Vec::new();
        for value in values() {
            if matches!(kind, Scalar::Distinct) && matches!(value, Value::Missing) {
                continue;
            }
            let distinct_values: &[Value<'_>] = if matches!(kind, Scalar::List) {
                match value {
                    Value::Array(values) => values,
                    value => std::slice::from_ref(value),
                }
            } else {
                std::slice::from_ref(value)
            };
            for value in distinct_values {
                let identity = identity(value);
                if !seen.contains(&identity) {
                    charge(budget, identity.len() + 48)?;
                    seen.insert(identity);
                    if matches!(kind, Scalar::List) {
                        charge(budget, value.size() + 32)?;
                        list.push(value.borrowed().into_owned());
                    }
                }
            }
        }
        return Ok(if matches!(kind, Scalar::List) {
            Value::Array(list)
        } else {
            Value::Number(seen.len() as f64)
        });
    }
    if matches!(kind, Scalar::Distinctish | Scalar::Hll | Scalar::HllSum) {
        let mut registers = [0u8; 256];
        for value in values() {
            if matches!(value, Value::Missing) {
                continue;
            }
            if matches!(kind, Scalar::HllSum) {
                if let Value::Bytes(raw) = value
                    && raw.len() == 261
                    && raw[4] == 8
                    && raw[5..].iter().all(|v| *v <= 25)
                {
                    for (a, b) in registers.iter_mut().zip(&raw[5..]) {
                        *a = (*a).max(*b);
                    }
                }
            } else {
                let hash = stable_hash(value);
                let hash = hash as u32 ^ (hash >> 32) as u32;
                let register = &mut registers[(hash >> 24) as usize];
                *register = (*register).max(hash.trailing_zeros().min(24) as u8 + 1);
            }
        }
        return Ok(if matches!(kind, Scalar::Hll) {
            let mut encoded = Vec::with_capacity(261);
            encoded.extend([0, 0, 0, 0, 8]);
            encoded.extend(registers);
            Value::Bytes(Cow::Owned(encoded))
        } else {
            Value::Number(hll_count(&registers))
        });
    }
    let (mut count, mut sum, mut mean, mut variance) = (0f64, 0., 0., 0.);
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    for value in values() {
        let items = match value {
            Value::Array(items) if matches!(kind, Scalar::Deviation) => items.as_slice(),
            value => std::slice::from_ref(value),
        };
        for x in items.iter().filter_map(Value::number) {
            count += 1.;
            sum += x;
            min = if min < x { min } else { x };
            max = if max > x { max } else { x };
            if count == 1. {
                mean = x;
                variance = 0.;
            } else {
                let delta = x - mean;
                mean += delta / count;
                variance += delta * (x - mean);
            }
        }
    }
    Ok(Value::Number(match kind {
        Scalar::Min => min,
        Scalar::Max => max,
        Scalar::Deviation if count <= 1. => 0.,
        Scalar::Deviation => (variance / (count - 1.)).sqrt(),
        _ if count == 0. => f64::NAN,
        Scalar::Sum => sum,
        Scalar::Average => sum / count,
        _ => unreachable!(),
    }))
}

fn stable_hash(value: &Value<'_>) -> u64 {
    fn feed(value: &Value<'_>, hash: &mut DefaultHasher) {
        match value {
            Value::Dual(value) => feed(&value.value, hash),
            Value::Null | Value::Missing => 1usize.hash(hash),
            Value::Number(n) => {
                2usize.hash(hash);
                n.to_ne_bytes().hash(hash);
            }
            Value::Bytes(bytes) => {
                3usize.hash(hash);
                bytes.as_ref().hash(hash);
            }
            Value::Array(values) => {
                4usize.hash(hash);
                for value in values {
                    feed(value, hash);
                }
            }
            Value::Map(values) => {
                5usize.hash(hash);
                for (name, value) in values {
                    feed(&Value::Bytes(Cow::Borrowed(name)), hash);
                    feed(value, hash);
                }
            }
        }
    }
    let mut hash = DefaultHasher::new();
    hash.write_u64(0x5f61767a);
    feed(value, &mut hash);
    hash.finish()
}
fn hll_count(registers: &[u8; 256]) -> f64 {
    let sum: f64 = registers.iter().map(|n| 1.0 / (1u32 << n) as f64).sum();
    let mut estimate = (0.7213 / (1.0 + 1.079 / 256.0)) * 256.0 * 256.0 / sum;
    if estimate <= 640. {
        let zeros = registers.iter().filter(|n| **n == 0).count();
        if zeros != 0 {
            estimate = 256. * (256. / zeros as f64).ln();
        }
    } else if estimate > 4_294_967_296. / 30. {
        estimate = -4_294_967_296. * (1. - estimate / 4_294_967_296.).ln();
    }
    estimate as usize as f64
}

struct Random(u64);
impl Random {
    fn new() -> io::Result<Self> {
        let mut seed = [0; 8];
        getrandom::fill(&mut seed).map_err(io::Error::other)?;
        Ok(Self(u64::from_ne_bytes(seed)))
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
        value ^ (value >> 31)
    }
    fn below(&mut self, count: usize) -> usize {
        let count = count as u64;
        let lower = count.wrapping_neg() % count;
        loop {
            let random = self.next();
            if random >= lower {
                return (random % count) as usize;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Sample {
    value: f64,
    weight: f32,
    delta: f32,
}
struct Quantiles {
    buffer: Vec<f64>,
    samples: Vec<Sample>,
    spare: Vec<Sample>,
    count: usize,
    resolution: usize,
    allocated: usize,
}
impl Quantiles {
    fn new(resolution: usize, budget: &mut usize) -> io::Result<Self> {
        let allocated = resolution * std::mem::size_of::<f64>();
        charge(budget, allocated)?;
        Ok(Self {
            buffer: Vec::with_capacity(resolution),
            samples: Vec::new(),
            spare: Vec::new(),
            count: 0,
            resolution,
            allocated,
        })
    }
    fn add(&mut self, value: f64, budget: &mut usize) -> io::Result<()> {
        self.buffer.push(value);
        if self.buffer.len() == self.resolution {
            self.flush(budget)?;
            self.compress();
        }
        Ok(())
    }
    fn flush(&mut self, budget: &mut usize) -> io::Result<()> {
        self.buffer
            .sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        let required = self.samples.len() + self.buffer.len();
        if required > self.spare.capacity() {
            let bytes = (required - self.spare.capacity()) * std::mem::size_of::<Sample>();
            charge(budget, bytes)?;
            self.allocated += bytes;
            self.spare.reserve_exact(required);
        }
        let mut prior = self.samples.drain(..).peekable();
        let mut rank = 0.;
        for value in self.buffer.drain(..) {
            while prior
                .peek()
                .is_some_and(|sample| sample.value.partial_cmp(&value) != Some(Ordering::Greater))
            {
                let sample = prior.next().unwrap();
                rank += sample.weight as f64;
                self.spare.push(sample);
            }
            let delta = if prior.peek().is_some() {
                ((0.02 * rank).floor() - 1.) as f32
            } else {
                0.
            };
            self.spare.push(Sample {
                value,
                weight: 1.,
                delta,
            });
            self.count += 1;
        }
        self.spare.extend(prior);
        std::mem::swap(&mut self.spare, &mut self.samples);
        Ok(())
    }
    fn compress(&mut self) {
        let Some(last) = self.samples.last().copied() else {
            return;
        };
        let mut parent = self.samples.len() - 1;
        let mut rank = self.count as f64 - 1. - last.weight as f64;
        for at in (0..parent).rev() {
            let sample = self.samples[at];
            let next = &mut self.samples[parent];
            if (sample.weight + next.weight + next.delta) as f64 <= 0.02 * rank {
                next.weight += sample.weight;
            } else {
                parent -= 1;
                self.samples[parent] = sample;
            }
            rank -= sample.weight as f64;
        }
        let retained = self.samples.len() - parent;
        self.samples.copy_within(parent.., 0);
        self.samples.truncate(retained);
    }
    fn query(&mut self, p: f64, budget: &mut usize) -> io::Result<f64> {
        if !self.buffer.is_empty() {
            self.flush(budget)?;
        }
        let target = (p * self.count as f64).ceil();
        let target = target + (0.01 * target).floor();
        let Some(first) = self.samples.first() else {
            return Ok(f64::NAN);
        };
        let (mut result, mut rank) = (first.value, 0.);
        for sample in self.samples.iter().skip(1) {
            if rank + sample.weight as f64 + sample.delta as f64 >= target {
                break;
            }
            rank += sample.weight as f64;
            result = sample.value;
        }
        Ok(result)
    }
}
