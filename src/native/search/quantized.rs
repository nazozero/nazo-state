//! Portable scalar quantizers used by graph fields. HNSW calibrates its
//! coordinate means; open-source SVS uses a global uniform scalar range.
use super::{Algorithm, Metric, Precision, VectorField};
use std::sync::Arc;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Calibration {
    Centered(Vec<f32>),
    Global(f32, f32),
}
pub(super) enum Point {
    Raw(Arc<[f64]>),
    Codes {
        bytes: Box<[u8]>,
        minimum: f32,
        step: f32,
    },
}
impl Point {
    pub(super) fn memory_bytes(&self) -> usize {
        match self {
            Self::Raw(values) => {
                std::mem::size_of_val(values.as_ref()) + 2 * std::mem::size_of::<usize>()
            }
            Self::Codes { bytes, .. } => bytes.len(),
        }
    }
    pub fn new(field: VectorField, coordinates: Arc<[f64]>) -> Self {
        if field.metric != Metric::Cosine {
            return Self::Raw(coordinates);
        }
        if field.precision == Precision::Float64 {
            let norm = coordinates.iter().map(|&x| x * x).sum::<f64>().sqrt();
            return if norm == 0. {
                Self::Raw(coordinates)
            } else {
                Self::Raw(coordinates.iter().map(|x| x / norm).collect())
            };
        }
        let norm = coordinates
            .iter()
            .map(|&x| (x as f32) * (x as f32))
            .sum::<f32>()
            .sqrt();
        if norm == 0.0 {
            return Self::Raw(coordinates);
        }
        Self::Raw(
            coordinates
                .iter()
                .map(|&x| f64::from(field.precision.normalized(x as f32 / norm)))
                .collect(),
        )
    }
    fn len(&self) -> usize {
        match self {
            Self::Raw(v) => v.len(),
            Self::Codes { bytes, .. } => bytes.len(),
        }
    }
    fn coordinate(&self, i: usize, model: Option<&Calibration>) -> f32 {
        match self {
            Self::Raw(v) => v[i] as f32,
            Self::Codes {
                bytes,
                minimum,
                step,
            } => {
                let centered = *minimum + *step * f32::from(bytes[i]);
                if let Some(Calibration::Centered(mean)) = model {
                    centered + mean[i]
                } else {
                    centered
                }
            }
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
            let pairs = a.iter().zip(b.iter());
            return match metric {
                Metric::L2 => pairs.map(|(a, b)| (a - b) * (a - b)).sum(),
                Metric::Ip | Metric::Cosine => 1. - pairs.map(|(a, b)| a * b).sum::<f64>(),
            };
        }
        let pairs = (0..self.len()).map(|i| (self.coordinate(i, model), rhs.coordinate(i, model)));
        f64::from(match metric {
            Metric::L2 => pairs.map(|(a, b)| (a - b) * (a - b)).sum(),
            Metric::Ip | Metric::Cosine => 1.0 - pairs.map(|(a, b)| a * b).sum::<f32>(),
        })
    }
    pub fn compress(&mut self, model: &Calibration) {
        let Self::Raw(values) = self else {
            return;
        };
        let input = |i| match model {
            Calibration::Centered(mean) => values[i] as f32 - mean[i],
            Calibration::Global(..) => values[i] as f32,
        };
        let (minimum, maximum) = match model {
            Calibration::Global(lo, hi) => (*lo, *hi),
            Calibration::Centered(_) => (0..values.len())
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
        let bytes = (0..values.len())
            .map(|i| ((input(i) - minimum) / step).round().clamp(0., 255.) as u8)
            .collect();
        *self = Self::Codes {
            minimum,
            step,
            bytes,
        };
    }
}
impl Calibration {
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
