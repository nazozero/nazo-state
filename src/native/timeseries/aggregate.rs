use super::Sample;
pub fn aggregate_samples(name: &[u8], rows: &[Sample]) -> f64 {
    let mut n = 0u64;
    let (mut sum, mut squares, mut first, mut last) = (0., 0., 0., 0.);
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    for &(_, v) in rows.iter().filter(|s| !s.1.is_nan()) {
        if n == 0 {
            first = v;
        }
        last = v;
        n += 1;
        sum += v;
        min = min.min(v);
        max = max.max(v);
        squares += v * v;
    }
    let count = n as f64;
    let mean = sum / count;
    let variance = (squares - 2. * sum * sum / count + mean.powi(2) * count) / count;
    match name {
        b"avg" => mean,
        b"sum" => sum,
        b"min" => min,
        b"max" => max,
        b"range" => max - min,
        b"first" => first,
        b"last" => last,
        b"var.p" => variance,
        b"std.p" => (variance).sqrt(),
        b"var.s" if n > 1 => variance * count / (count - 1.),
        b"std.s" if n > 1 => (variance * count / (count - 1.)).sqrt(),
        _ => 0.,
    }
}

// Interpolate the two bucket boundaries and integrate the linear segments.
// Samples immediately outside the query range are valid boundary neighbors.
pub fn weighted_average(rows: &[Sample], begin: usize, end: usize, lo: u64, hi: u64) -> f64 {
    let mut points = Vec::new();
    if let Some(s) = rows[..begin].iter().rev().find(|s| !s.1.is_nan()) {
        points.push(*s);
    }
    points.extend(rows[begin..end].iter().copied().filter(|s| !s.1.is_nan()));
    if let Some(s) = rows[end..].iter().find(|s| !s.1.is_nan()) {
        points.push(*s);
    }
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return f64::NAN;
    };
    if first.0 == last.0 {
        return first.1;
    }
    if hi <= first.0 {
        return first.1;
    }
    if lo >= last.0 {
        return last.1;
    }
    let (lo, hi) = (lo.max(first.0), hi.min(last.0));
    let mut area = 0.;
    for pair in points.windows(2) {
        let [(a, v), (b, w)] = *pair else {
            unreachable!()
        };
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
    area / (hi - lo) as f64
}
