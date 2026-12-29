//! Persistent state for an unfinished compaction bucket. Its inputs may already
//! have left the source's retention window, so a sample scan cannot replace it.
use super::{Sample, corrupt, read64};
use std::io;

#[derive(Clone, Copy, Debug)]
pub struct OpenBucket {
    pub start: Option<u64>,
    pub valid: bool,
    pub context: Context,
}

#[derive(Clone, Copy, Debug)]
pub enum Context {
    Single {
        value: f64,
        timestamp: u64,
        fresh: bool,
    },
    First {
        value: f64,
        timestamp: u64,
        empty: bool,
    },
    Average {
        value: f64,
        count: f64,
        overflow: bool,
    },
    Extrema {
        min: f64,
        max: f64,
    },
    Variance {
        sum: f64,
        squares: f64,
        count: u64,
    },
    TimeWeighted(TimeWeighted),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TimeWeighted {
    pub area: f64,
    pub previous_time: u64,
    pub previous_value: f64,
    pub start: u64,
    pub end: u64,
    pub first: u64,
    pub last: u64,
    pub first_bucket: bool,
    pub count: u64,
    pub reverse: bool,
}

impl Context {
    pub fn new(op: &[u8]) -> io::Result<Self> {
        Ok(match op {
            b"min" | b"max" | b"range" => Self::Extrema {
                min: f64::MAX,
                max: -f64::MAX,
            },
            b"first" => Self::First {
                value: 0.,
                timestamp: 0,
                empty: true,
            },
            b"avg" => Self::Average {
                value: 0.,
                count: 0.,
                overflow: false,
            },
            b"std.p" | b"std.s" | b"var.p" | b"var.s" => Self::Variance {
                sum: 0.,
                squares: 0.,
                count: 0,
            },
            b"twa" => Self::TimeWeighted(TimeWeighted {
                first_bucket: true,
                ..Default::default()
            }),
            b"sum" | b"count" | b"countnan" | b"countall" | b"last" => Self::Single {
                value: if op == b"last" { f64::NAN } else { 0. },
                timestamp: 0,
                fresh: true,
            },
            _ => return Err(corrupt()),
        })
    }
    pub fn accepts(op: &[u8], value: f64) -> bool {
        if op == b"countall" {
            true
        } else if op == b"countnan" {
            value.is_nan()
        } else {
            !value.is_nan()
        }
    }
    #[inline]
    pub fn append(&mut self, op: &[u8], sample: Sample) {
        self.append_all(op, std::iter::once(sample))
    }
    // Specialize the single-sample iterator in the compaction write path.
    #[inline(always)]
    pub(super) fn append_all(&mut self, op: &[u8], samples: impl Iterator<Item = Sample>) {
        match self {
            Self::Single {
                value,
                timestamp: at,
                fresh,
            } => {
                for (timestamp, incoming) in samples {
                    match op {
                        b"sum" => *value += incoming,
                        b"last" => {
                            if *fresh || timestamp >= *at {
                                *value = incoming;
                                *at = timestamp;
                                *fresh = false;
                            }
                        }
                        _ => *value += 1.,
                    }
                }
            }
            Self::First {
                value,
                timestamp: at,
                empty,
            } => {
                for (timestamp, incoming) in samples {
                    if *empty || timestamp < *at {
                        *value = incoming;
                        *at = timestamp;
                        *empty = false;
                    }
                }
            }
            Self::Average {
                value,
                count,
                overflow,
            } => {
                let mut samples = samples;
                while !*overflow {
                    let Some((_, incoming)) = samples.next() else {
                        return;
                    };
                    *count += 1.;
                    let total = *value + incoming;
                    // Only a sum rounded to MAX or infinity can exceed the
                    // threshold used by a persisted compaction bucket.
                    if total.abs() >= f64::MAX
                        && (*value < 0.) == (incoming < 0.)
                        && value.abs() > f64::MAX - incoming.abs()
                    {
                        *value = average_after_overflow(*value, incoming, *count, false);
                        *overflow = true;
                    } else {
                        *value = total;
                    }
                }
                for (_, incoming) in samples {
                    *count += 1.;
                    *value = average_after_overflow(*value, incoming, *count, true);
                }
            }
            Self::Extrema { min, max } => {
                for (_, incoming) in samples {
                    if op != b"max" && incoming < *min {
                        *min = incoming;
                    }
                    if op != b"min" && incoming > *max {
                        *max = incoming;
                    }
                }
            }
            Self::Variance {
                sum,
                squares,
                count,
            } => {
                for (_, incoming) in samples {
                    *count += 1;
                    *sum += incoming;
                    *squares += incoming * incoming;
                }
            }
            Self::TimeWeighted(state) => {
                for sample in samples {
                    state.append(sample);
                }
            }
        }
    }
    pub fn value(&self, op: &[u8]) -> f64 {
        match *self {
            Self::Single { value, .. } | Self::First { value, .. } => value,
            Self::Average {
                value,
                count,
                overflow,
            } => {
                if overflow {
                    value
                } else {
                    value / count
                }
            }
            Self::Extrema { min, max } => match op {
                b"min" => min,
                b"max" => max,
                _ => max - min,
            },
            Self::Variance {
                sum,
                squares,
                count,
            } => {
                if count == 0 {
                    return 0.;
                }
                let n = count as f64;
                let mean = sum / n;
                let mut value = (squares - 2. * sum * sum / n + mean * mean * n) / n;
                if op.ends_with(b".s") {
                    value = if count == 1 { 0. } else { value * n / (n - 1.) };
                }
                if op.starts_with(b"std") {
                    value.sqrt()
                } else {
                    value
                }
            }
            Self::TimeWeighted(state) => {
                if state.last == state.first {
                    state.previous_value
                } else {
                    state.area / state.last.abs_diff(state.first) as f64
                }
            }
        }
    }
    pub fn reset(&mut self, op: &[u8]) -> io::Result<()> {
        if op == b"last" {
            if let Self::Single { fresh, .. } = self {
                *fresh = true;
            }
        } else {
            *self = Self::new(op)?;
        }
        Ok(())
    }
    pub fn set_bounds(&mut self, start: u64, end: u64) {
        if let Self::TimeWeighted(state) = self {
            (state.start, state.end) = if state.reverse {
                (end, start)
            } else {
                (start, end)
            };
        }
    }
    pub fn seed_previous(&mut self, sample: Sample) {
        if let Self::TimeWeighted(state) = self {
            state.previous_time = sample.0;
            state.previous_value = sample.1;
            state.first_bucket = false;
        }
    }
    pub fn finish_with_next(&mut self, sample: Sample) {
        if let Self::TimeWeighted(state) = self {
            state.finish_with_next(sample);
        }
    }
    pub fn previous(&self) -> Option<Sample> {
        if let Self::TimeWeighted(state) = self {
            Some((state.previous_time, state.previous_value))
        } else {
            None
        }
    }
    pub(super) fn encode(&self, out: &mut Vec<u8>) {
        let mut emit = |word: u64| out.extend(word.to_le_bytes());
        match *self {
            Self::Single {
                value,
                timestamp,
                fresh,
            } => {
                emit(value.to_bits());
                emit(timestamp);
                emit(u64::from(fresh));
            }
            Self::First {
                value,
                timestamp,
                empty,
            } => {
                emit(value.to_bits());
                emit(timestamp);
                emit(u64::from(empty));
            }
            Self::Average {
                value,
                count,
                overflow,
            } => {
                emit(value.to_bits());
                emit(count.to_bits());
                emit(u64::from(overflow));
            }
            Self::Extrema { min, max } => {
                emit(max.to_bits());
                emit(min.to_bits());
            }
            Self::Variance {
                sum,
                squares,
                count,
            } => {
                emit(sum.to_bits());
                emit(squares.to_bits());
                emit(count);
            }
            Self::TimeWeighted(s) => {
                for value in [
                    s.area.to_bits(),
                    s.previous_time,
                    s.previous_value.to_bits(),
                    s.start,
                    s.end,
                    s.first,
                    s.last,
                    u64::from(s.first_bucket),
                    s.count,
                    u64::from(s.reverse),
                ] {
                    emit(value);
                }
            }
        }
    }
    pub(super) fn decode(op: &[u8], input: &mut &[u8]) -> io::Result<Self> {
        let mut context = Self::new(op)?;
        match &mut context {
            Self::Single {
                value,
                timestamp,
                fresh,
            } => {
                *value = f64::from_bits(read64(input)?);
                *timestamp = read64(input)?;
                *fresh = read64(input)? != 0;
            }
            Self::First {
                value,
                timestamp,
                empty,
            } => {
                *value = f64::from_bits(read64(input)?);
                *timestamp = read64(input)?;
                *empty = read64(input)? != 0;
            }
            Self::Average {
                value,
                count,
                overflow,
            } => {
                *value = f64::from_bits(read64(input)?);
                *count = f64::from_bits(read64(input)?);
                *overflow = read64(input)? != 0;
            }
            Self::Extrema { min, max } => {
                *max = f64::from_bits(read64(input)?);
                *min = f64::from_bits(read64(input)?);
            }
            Self::Variance {
                sum,
                squares,
                count,
            } => {
                *sum = f64::from_bits(read64(input)?);
                *squares = f64::from_bits(read64(input)?);
                *count = read64(input)?;
            }
            Self::TimeWeighted(s) => {
                s.area = f64::from_bits(read64(input)?);
                s.previous_time = read64(input)?;
                s.previous_value = f64::from_bits(read64(input)?);
                s.start = read64(input)?;
                s.end = read64(input)?;
                s.first = read64(input)?;
                s.last = read64(input)?;
                s.first_bucket = read64(input)? != 0;
                s.count = read64(input)?;
                s.reverse = read64(input)? != 0;
            }
        }
        Ok(context)
    }
}

impl TimeWeighted {
    fn ordered(&self, next: Sample) -> (u64, f64, u64, f64) {
        if self.reverse {
            (next.0, next.1, self.previous_time, self.previous_value)
        } else {
            (self.previous_time, self.previous_value, next.0, next.1)
        }
    }
    fn append(&mut self, next: Sample) {
        let (t1, v1, t2, v2) = self.ordered(next);
        if self.count == 0 {
            if self.first_bucket {
                self.first = next.0;
            } else {
                self.first = self.start;
                let boundary = v1
                    + (self.start.wrapping_sub(t1) as f64 * (v2 - v1)) / t2.wrapping_sub(t1) as f64;
                self.area += if self.reverse {
                    ((boundary + v1) * self.start.wrapping_sub(t1) as f64) / 2.
                } else {
                    ((boundary + v2) * t2.wrapping_sub(self.start) as f64) / 2.
                };
            }
        } else {
            self.area += ((v1 + v2) * t2.wrapping_sub(t1) as f64) / 2.;
        }
        self.last = next.0;
        self.previous_time = next.0;
        self.previous_value = next.1;
        self.count += 1;
    }
    fn finish_with_next(&mut self, next: Sample) {
        let (t1, v1, t2, v2) = self.ordered(next);
        let boundary =
            v1 + (self.end.wrapping_sub(t1) as f64 * (v2 - v1)) / t2.wrapping_sub(t1) as f64;
        self.area += if self.reverse {
            ((boundary + v2) * t2.wrapping_sub(self.end) as f64) / 2.
        } else {
            ((boundary + v1) * self.end.wrapping_sub(t1) as f64) / 2.
        };
        self.last = self.end;
    }
}

fn average_after_overflow(value: f64, incoming: f64, count: f64, averaged: bool) -> f64 {
    use rustc_apfloat::{
        Float, FloatConvert,
        ieee::{Double, X87DoubleExtended},
    };
    let extended = |v: f64| -> X87DoubleExtended {
        Double::from_bits(u128::from(v.to_bits()))
            .convert(&mut false)
            .value
    };
    let n = extended(count);
    let mut sum = (extended(value) / n).value;
    if averaged {
        sum = (sum * extended(count - 1.)).value;
    }
    let result = (sum + (extended(incoming) / n).value).value;
    let value: Double = result.convert(&mut false).value;
    f64::from_bits(value.to_bits() as u64)
}
