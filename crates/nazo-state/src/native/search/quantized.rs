//! Portable scalar quantizers used by graph fields. HNSW calibrates its
//! coordinate means; open-source SVS uses a global uniform scalar range.
use super::{Algorithm, Metric, Precision, VectorField};
use crate::native::ann::distance;
use std::sync::Arc;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Calibration {
    Centered(Vec<f32>),
    Global(f32, f32),
}
#[derive(Clone, Copy)]
pub(super) struct Scale {
    minimum: f32,
    step: f32,
}
impl Scale {
    pub(super) fn decode(self, i: usize, code: i8, model: &Calibration) -> f32 {
        let centered = self.minimum + self.step * (f32::from(code) + 128.);
        match model {
            Calibration::Centered(mean) => centered + mean[i],
            Calibration::Global(..) => centered,
        }
    }
}
pub(super) enum Point {
    Raw(Arc<[f64]>),
    Float(Box<[f32]>),
    Codes { bytes: Box<[i8]>, scale: Scale },
}
impl Point {
    #[cfg(test)]
    pub(super) fn memory_bytes(&self) -> usize {
        match self {
            Self::Raw(values) => {
                std::mem::size_of_val(values.as_ref()) + 2 * std::mem::size_of::<usize>()
            }
            Self::Float(values) => std::mem::size_of_val(values.as_ref()),
            Self::Codes { bytes, .. } => bytes.len(),
        }
    }
    pub fn new(field: VectorField, coordinates: Arc<[f64]>) -> Self {
        if field.precision == Precision::Float64 {
            if field.metric != Metric::Cosine {
                return Self::Raw(coordinates);
            }
            let norm = coordinates.iter().map(|&x| x * x).sum::<f64>().sqrt();
            return Self::Raw(coordinates.iter().map(|x| x / norm).collect());
        }
        Self::float(field, &coordinates)
    }
    pub(super) fn query(field: VectorField, coordinates: &[f64]) -> Self {
        if field.precision == Precision::Float64 {
            Self::new(field, coordinates.into())
        } else {
            Self::float(field, coordinates)
        }
    }
    fn float(field: VectorField, coordinates: &[f64]) -> Self {
        // All other precisions already score and calibrate in f32.
        let values = coordinates.iter().map(|&x| x as f32);
        if field.metric != Metric::Cosine {
            return Self::Float(values.collect());
        }
        let norm = field.precision.norm_f32(values.clone());
        Self::Float(
            values
                .map(|x| field.precision.normalized(x / norm))
                .collect(),
        )
    }
    pub(super) fn route(&self) -> std::borrow::Cow<'_, [f32]> {
        match self {
            Self::Float(values) => std::borrow::Cow::Borrowed(values),
            Self::Raw(values) => values.iter().map(|&v| v as f32).collect(),
            Self::Codes { .. } => unreachable!(),
        }
    }
    fn len(&self) -> usize {
        match self {
            Self::Raw(v) => v.len(),
            Self::Float(v) => v.len(),
            Self::Codes { bytes, .. } => bytes.len(),
        }
    }
    fn coordinate(&self, i: usize, model: Option<&Calibration>) -> f32 {
        match self {
            Self::Raw(v) => v[i] as f32,
            Self::Float(v) => v[i],
            Self::Codes { bytes, scale } => scale.decode(i, bytes[i], model.unwrap()),
        }
    }
    pub fn distance(
        &self,
        rhs: &Point,
        metric: Metric,
        precision: Precision,
        model: Option<&Calibration>,
    ) -> f64 {
        if precision == Precision::Float64
            && model.is_none()
            && let (Self::Raw(a), Self::Raw(b)) = (self, rhs)
        {
            if a.len() >= 8 {
                let score = distance::ordered_f64(a, b, metric == Metric::L2);
                // total_cmp observes the NaN payload chosen by the scalar expression.
                if !score.is_nan() {
                    return score;
                }
            }
            let pairs = a.iter().zip(b.iter());
            return match metric {
                Metric::L2 => pairs.map(|(a, b)| (a - b) * (a - b)).sum(),
                Metric::Ip | Metric::Cosine => 1. - pairs.map(|(a, b)| a * b).sum::<f64>(),
            };
        }
        if let (Self::Float(a), Self::Float(b)) = (self, rhs) {
            return metric.score_f32(a.iter().copied().zip(b.iter().copied()));
        }
        metric.score_f32(
            (0..self.len()).map(|i| (self.coordinate(i, model), rhs.coordinate(i, model))),
        )
    }
    pub(super) fn compressed(&self, model: &Calibration) -> Self {
        let len = self.len();
        let input = |i| match model {
            Calibration::Centered(mean) => self.coordinate(i, None) - mean[i],
            Calibration::Global(..) => self.coordinate(i, None),
        };
        let (minimum, maximum) = match model {
            Calibration::Global(lo, hi) => (*lo, *hi),
            Calibration::Centered(_) => (0..len)
                .map(input)
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), x| {
                    (lo.min(x), hi.max(x))
                }),
        };
        let step = if minimum == maximum {
            1.0
        } else {
            (maximum - minimum) / 255.0
        };
        // DiskANN uses signed codes for navigation. The offset is exact and
        // the per-row scale remains the authority for protocol scores.
        let bytes = (0..len)
            .map(|i| (((input(i) - minimum) / step).round().clamp(0., 255.) as u8 ^ 0x80) as i8)
            .collect();
        Self::Codes {
            scale: Scale { minimum, step },
            bytes,
        }
    }
}
impl Calibration {
    pub(super) fn probe(&self, metric: Metric, query: &Point) -> Box<[i8]> {
        // Each centered row has its own additive zero point. Projecting
        // the cosine probe off the constant direction cancels that term
        // in every dot product. Final scoring uses the original query.
        if let (Self::Centered(_), Metric::Cosine, Point::Float(values)) = (self, metric, query) {
            let mean = values.iter().sum::<f32>() / values.len() as f32;
            let peak = values.iter().map(|x| (x - mean).abs()).fold(0., f32::max);
            if peak > 0. {
                return values
                    .iter()
                    .map(|x| ((x - mean) / peak * 127.).round() as i8)
                    .collect();
            }
        }
        let Point::Codes { bytes, .. } = query.compressed(self) else {
            unreachable!()
        };
        bytes
    }

    pub(super) fn fit<'a>(field: VectorField, points: impl Iterator<Item = &'a Point>) -> Self {
        if field.algorithm == Algorithm::Vamana {
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for point in points {
                for i in 0..field.dim {
                    let v = point.coordinate(i, None);
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            Self::Global(lo, hi)
        } else {
            let mut mean = vec![0.; field.dim];
            let mut count = 0;
            for point in points {
                count += 1;
                for (i, sum) in mean.iter_mut().enumerate() {
                    *sum += f64::from(point.coordinate(i, None));
                }
            }
            Self::Centered(
                mean.into_iter()
                    .map(|x| (x / f64::from(count)) as f32)
                    .collect(),
            )
        }
    }
}

impl Metric {
    pub(super) fn score_f32(self, pairs: impl ExactSizeIterator<Item = (f32, f32)>) -> f64 {
        f64::from(distance::ordered_f32(pairs, self == Self::L2))
    }
}
