use super::{
    Args, Change, Engine, RespVersion, bulk, count, float, int, integer, invalid, io, resp, score,
};
use nazo_state::native::{encode_sorted_set, sorted_set_members};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
enum Aggregation {
    Sum,
    Min,
    Max,
    Count,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Difference,
    Union,
    Intersection,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Members,
    Store,
    Cardinality,
}

struct Options {
    weights: Vec<f64>,
    aggregation: Aggregation,
    scores: bool,
    limit: usize,
}

impl Options {
    fn parse(
        a: Args<'_>,
        start: usize,
        keys: usize,
        operation: Operation,
        output: Output,
    ) -> io::Result<Self> {
        let mut options = Self {
            weights: vec![1.; keys],
            aggregation: Aggregation::Sum,
            scores: false,
            limit: 0,
        };
        let mut i = start;
        while i < a.len() {
            let token = a.at(i);
            i += 1;
            if operation != Operation::Difference
                && output != Output::Cardinality
                && token.eq_ignore_ascii_case(b"WEIGHTS")
                && keys <= a.len() - i
            {
                for value in &mut options.weights {
                    *value =
                        score(a.at(i)).map_err(|_| invalid("ERR weight value is not a float"))?;
                    i += 1;
                }
            } else if operation != Operation::Difference
                && output != Output::Cardinality
                && token.eq_ignore_ascii_case(b"AGGREGATE")
                && i < a.len()
            {
                let aggregate = a.at(i);
                options.aggregation = if aggregate.eq_ignore_ascii_case(b"SUM") {
                    Aggregation::Sum
                } else if aggregate.eq_ignore_ascii_case(b"MIN") {
                    Aggregation::Min
                } else if aggregate.eq_ignore_ascii_case(b"MAX") {
                    Aggregation::Max
                } else if aggregate.eq_ignore_ascii_case(b"COUNT") {
                    Aggregation::Count
                } else {
                    return Err(invalid("ERR syntax error"));
                };
                i += 1;
            } else if output == Output::Members && token.eq_ignore_ascii_case(b"WITHSCORES") {
                options.scores = true;
            } else if output == Output::Cardinality
                && token.eq_ignore_ascii_case(b"LIMIT")
                && i < a.len()
            {
                options.limit =
                    integer(a.at(i)).map_err(|_| invalid("ERR LIMIT can't be negative"))?;
                i += 1;
            } else {
                return Err(invalid("ERR syntax error"));
            }
        }
        Ok(options)
    }
    fn contribution(&self, value: f64, source: usize) -> f64 {
        let value = if matches!(self.aggregation, Aggregation::Count) {
            self.weights[source]
        } else {
            value * self.weights[source]
        };
        if value.is_nan() || value == 0. {
            0.
        } else {
            value
        }
    }
    fn merge(&self, a: f64, b: f64) -> f64 {
        match self.aggregation {
            Aggregation::Min => a.min(b),
            Aggregation::Max => a.max(b),
            Aggregation::Sum | Aggregation::Count => {
                let value = a + b;
                if value.is_nan() || value == 0. {
                    0.
                } else {
                    value
                }
            }
        }
    }
}

fn combine<'a>(
    sources: &[BTreeMap<&'a [u8], f64>],
    operation: Operation,
    options: &Options,
) -> BTreeMap<&'a [u8], f64> {
    let mut order: Vec<_> = (0..sources.len()).collect();
    if operation != Operation::Difference {
        order.sort_by_key(|&i| sources[i].len());
    }
    let first = order[0];
    let mut result: BTreeMap<_, _> = sources[first]
        .iter()
        .map(|(&member, &score)| {
            (
                member,
                if operation == Operation::Difference {
                    score
                } else {
                    options.contribution(score, first)
                },
            )
        })
        .collect();
    for &i in &order[1..] {
        if operation == Operation::Union {
            for (&member, &score) in &sources[i] {
                let value = options.contribution(score, i);
                result
                    .entry(member)
                    .and_modify(|current| *current = options.merge(*current, value))
                    .or_insert(value);
            }
        } else if operation == Operation::Intersection {
            result.retain(|member, value| {
                if let Some(&score) = sources[i].get(member) {
                    *value = options.merge(*value, options.contribution(score, i));
                    true
                } else {
                    false
                }
            });
        } else {
            result.retain(|member, _| !sources[i].contains_key(member));
        }
    }
    result
}

pub(super) fn run<E: Engine>(
    engine: &E,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    let (operation, output) = match name {
        b"ZUNION" => (Operation::Union, Output::Members),
        b"ZINTER" => (Operation::Intersection, Output::Members),
        b"ZDIFF" => (Operation::Difference, Output::Members),
        b"ZUNIONSTORE" => (Operation::Union, Output::Store),
        b"ZINTERSTORE" => (Operation::Intersection, Output::Store),
        b"ZDIFFSTORE" => (Operation::Difference, Output::Store),
        b"ZINTERCARD" => (Operation::Intersection, Output::Cardinality),
        _ => return Ok(false),
    };
    let number = if output == Output::Store { 2 } else { 1 };
    if a.len() < number + 2 {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let length = integer::<i64>(a.at(number))?;
    if length < 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "ERR at least 1 input key is needed for '{}' command",
                String::from_utf8_lossy(name).to_ascii_lowercase()
            ),
        ));
    }
    let length = length as usize;
    if length > a.len() - number - 1 {
        return Err(invalid("ERR syntax error"));
    }
    let source: Vec<_> = a.tail(number + 1).take(length).collect();
    let compute = |values: &[Option<&[u8]>]| -> io::Result<(Change<Vec<u8>>, usize)> {
        let sources = values
            .iter()
            .map(|value| sorted_set_members(*value, true))
            .collect::<io::Result<Vec<_>>>()?;
        let options = Options::parse(a, number + 1 + length, length, operation, output)?;
        let result = combine(&sources, operation, &options);
        let size = result.len();
        Ok((encode_sorted_set(result)?, size))
    };
    if output == Output::Store {
        let mut keys = source.clone();
        keys.push(a.at(1));
        keys.sort_unstable();
        keys.dedup();
        let size = engine.indexed_commit(&keys, |original| {
            let values: Vec<_> = source
                .iter()
                .map(|key| original[keys.binary_search(key).unwrap()].map(|row| row.value))
                .collect();
            let (change, size) = compute(&values)?;
            let index = keys.binary_search(&a.at(1)).unwrap();
            let mut edits: Vec<_> = original.iter().map(|_| Change::Keep.into()).collect();
            if size != 0 || original[index].is_some() {
                edits[index] = change.into();
            }
            Ok((edits, size))
        })?;
        if size != 0 {
            engine.list_pushed(a.at(1));
        }
        int(out, size as i64);
    } else {
        engine.read_many_dyn(&source, |values| -> io::Result<()> {
            let sources = values
                .iter()
                .map(|value| sorted_set_members(*value, true))
                .collect::<io::Result<Vec<_>>>()?;
            let options = Options::parse(a, number + 1 + length, length, operation, output)?;
            let result = combine(&sources, operation, &options);
            if output == Output::Cardinality {
                int(
                    out,
                    if options.limit == 0 {
                        result.len()
                    } else {
                        result.len().min(options.limit)
                    } as i64,
                );
            } else {
                let mut rows: Vec<_> = result.into_iter().collect();
                rows.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(b.0)));
                let nested = options.scores && ver == RespVersion::Resp3;
                count(
                    out,
                    b'*',
                    rows.len() * if options.scores && !nested { 2 } else { 1 },
                );
                for (member, score) in rows {
                    if nested {
                        count(out, b'*', 2);
                    }
                    bulk(out, Some(member));
                    if options.scores {
                        float(out, score, ver);
                    }
                }
            }
            Ok(())
        })??;
    }
    Ok(true)
}
