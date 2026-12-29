use super::{Sample, context::Context};

pub fn aggregate_samples(name: &[u8], rows: &[Sample]) -> f64 {
    aggregate_values(name, rows.iter().map(|&(_, value)| value))
}

/// Aggregate a bucket or a group without collecting timestamped samples.
pub fn aggregate_values(name: &[u8], values: impl Iterator<Item = f64>) -> f64 {
    let mut values = values.filter(|v| !v.is_nan());
    let Some(first) = values.next() else {
        return f64::NAN;
    };
    match name {
        b"count" => (1 + values.count()) as f64,
        b"first" => first,
        b"last" => values.last().unwrap_or(first),
        b"min" => values.fold(first, f64::min),
        b"max" => values.fold(first, f64::max),
        b"range" => {
            let (min, max) = values.fold((first, first), |(min, max), v| (min.min(v), max.max(v)));
            max - min
        }
        b"sum" => values.fold(first, |sum, v| sum + v),
        _ => {
            let Ok(mut context) = Context::new(name) else {
                return 0.;
            };
            context.append(name, (0, first));
            for v in values {
                context.append(name, (0, v));
            }
            context.value(name)
        }
    }
}

// Interpolate the two bucket boundaries and integrate the linear segments.
// Samples immediately outside the query range are valid boundary neighbors.
pub fn weighted_average(rows: &[Sample], begin: usize, end: usize, lo: u64, hi: u64) -> f64 {
    let mut points = rows[..begin]
        .iter()
        .rev()
        .find(|s| !s.1.is_nan())
        .into_iter()
        .chain(rows[begin..end].iter().filter(|s| !s.1.is_nan()))
        .chain(rows[end..].iter().find(|s| !s.1.is_nan()))
        .copied();
    let Some(first) = points.next() else {
        return f64::NAN;
    };
    if hi <= first.0 {
        return first.1;
    }
    let lo = lo.max(first.0);
    let mut previous = first;
    let mut area = 0.;
    for (b, w) in points {
        let (a, v) = previous;
        previous = (b, w);
        let (left, right) = (lo.max(a), hi.min(b));
        if right < left {
            continue;
        }
        let at = |time: u64| v + (w - v) * (time - a) as f64 / (b - a) as f64;
        if lo == hi {
            return at(left);
        }
        area += (at(left) + at(right)) * 0.5 * (right - left) as f64;
    }
    if lo >= previous.0 {
        previous.1
    } else {
        area / (hi.min(previous.0) - lo) as f64
    }
}
