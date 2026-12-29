use super::{Sample, context::Context};

pub fn aggregate_samples(name: &[u8], rows: &[Sample]) -> f64 {
    if let Some(value) = aggregate(name, rows.iter().map(|&(_, value)| value)) {
        return value;
    }
    match name {
        b"min" => f64::INFINITY,
        b"max" | b"range" => f64::NEG_INFINITY,
        b"avg" | b"std.p" | b"var.p" => f64::NAN,
        _ => 0.,
    }
}

/// Group reducers leave an all-NaN group missing, even for sum and count.
pub fn aggregate_values(name: &[u8], values: impl Iterator<Item = f64>) -> f64 {
    if name == b"count" {
        return match values.filter(|v| !v.is_nan()).count() {
            0 => f64::NAN,
            n => n as f64,
        };
    }
    aggregate(name, values).unwrap_or(f64::NAN)
}

fn aggregate(name: &[u8], values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut values = values.filter(|v| !v.is_nan());
    let first = values.next()?;
    Some(match name {
        b"first" => first,
        b"last" => values.last().unwrap_or(first),
        b"min" => values.fold(first, f64::min),
        b"max" => values.fold(first, f64::max),
        b"range" => {
            let (min, max) = values.fold((first, first), |(min, max), v| (min.min(v), max.max(v)));
            max - min
        }
        b"sum" => std::iter::once(first)
            .chain(values)
            .fold(0., |sum, v| sum + v),
        b"avg" | b"std.s" | b"std.p" | b"var.s" | b"var.p" => {
            let mut context = Context::new(name).ok()?;
            context.append_all(name, std::iter::once(first).chain(values).map(|v| (0, v)));
            context.value(name)
        }
        _ => 0.,
    })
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
            return if left == b { w } else { at(left) };
        }
        area += (at(left) + at(right)) * 0.5 * (right - left) as f64;
    }
    if lo >= previous.0 {
        previous.1
    } else {
        area / (hi.min(previous.0) - lo) as f64
    }
}
