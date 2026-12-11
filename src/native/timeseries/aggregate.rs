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
    let before = rows[..begin].iter().rev().find(|s| !s.1.is_nan());
    let middle = rows[begin..end].iter().filter(|s| !s.1.is_nan());
    let after = rows[end..].iter().find(|s| !s.1.is_nan());
    // The boundary neighbors and in-bucket observations already form the
    // required ordered stream. Keep the same segment and accumulation order
    // without copying every point into a temporary allocation per bucket.
    let mut points = before.into_iter().chain(middle).chain(after).copied();
    let Some(first) = points.next() else {
        return f64::NAN;
    };
    let last = points.clone().next_back().unwrap_or(first);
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
    let mut previous = first;
    for next in points {
        let (a, v) = previous;
        let (b, w) = next;
        previous = next;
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

#[cfg(test)]
mod tests {
    use super::*;

    // Frozen materializing implementation: compare the floating-point result
    // bits, including signed zero and NaN payloads, rather than a tolerance.
    fn materialized(rows: &[Sample], begin: usize, end: usize, lo: u64, hi: u64) -> f64 {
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

    fn assert_same(rows: &[Sample], begin: usize, end: usize, lo: u64, hi: u64) {
        assert_eq!(
            weighted_average(rows, begin, end, lo, hi).to_bits(),
            materialized(rows, begin, end, lo, hi).to_bits(),
            "begin={begin} end={end} lo={lo} hi={hi} rows={rows:?}",
        );
    }

    #[test]
    fn time_weighted_stream_keeps_boundary_interpolation_and_empty_buckets() {
        let rows = [(0, 0.), (10, 10.), (20, 0.)];
        assert_eq!(weighted_average(&rows, 1, 2, 5, 15), 7.5);
        assert_eq!(weighted_average(&rows, 1, 1, 2, 8), 5.);
        assert_eq!(weighted_average(&rows, 1, 2, 10, 10), 10.);
        for begin in 0..=rows.len() {
            for end in begin..=rows.len() {
                for lo in 0..=21 {
                    for hi in lo..=21 {
                        assert_same(&rows, begin, end, lo, hi);
                    }
                }
            }
        }
    }

    #[test]
    fn time_weighted_stream_preserves_ieee_bits_and_large_timestamps() {
        let values = [
            0.,
            -0.,
            1.,
            -1.,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
            f64::MAX,
            -f64::MAX,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::from_bits(0x7ff8_0000_0000_0042),
            f64::from_bits(0xfff8_0000_0000_0011),
        ];
        for base in [0, 1_u64 << 53, u64::MAX - 100] {
            for rotation in 0..values.len() {
                let rows: Vec<_> = (0..values.len())
                    .map(|i| (base + i as u64 * 7, values[(i + rotation) % values.len()]))
                    .collect();
                for begin in 0..=rows.len() {
                    for end in begin..=rows.len() {
                        for (lo, hi) in [
                            (base, base + 90),
                            (base + 5, base + 71),
                            (base + 31, base + 31),
                            (base + 83, base + 90),
                        ] {
                            assert_same(&rows, begin, end, lo, hi);
                        }
                    }
                }
            }
        }
        for rows in [
            vec![],
            vec![(3, f64::NAN)],
            vec![(3, f64::NAN), (7, f64::NAN)],
        ] {
            for begin in 0..=rows.len() {
                for end in begin..=rows.len() {
                    assert_same(&rows, begin, end, 0, 10);
                }
            }
        }
    }

    #[test]
    fn time_weighted_stream_matches_materialized_random_finite_segments() {
        let mut random = 0x811c_9dc5_85eb_ca6b_u64;
        for _ in 0..256 {
            let mut timestamp = 0;
            let mut rows = Vec::new();
            for _ in 0..31 {
                random ^= random << 13;
                random ^= random >> 7;
                random ^= random << 17;
                timestamp += 1 + (random & 31);
                let value = f64::from_bits(random & 0xffef_ffff_ffff_ffff);
                rows.push((timestamp, value));
            }
            for begin in [0, 1, 15, 30, 31] {
                for end in [begin, 31] {
                    assert_same(&rows, begin, end, 0, timestamp + 1);
                    assert_same(&rows, begin, end, timestamp / 3, timestamp * 2 / 3);
                }
            }
        }
    }
}
