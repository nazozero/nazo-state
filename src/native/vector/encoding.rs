use super::{corrupt, invalid};
use std::{borrow::Cow, io};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Quantization {
    Float,
    #[default]
    Q8,
    Binary,
}

impl Quantization {
    pub fn name(self) -> &'static str {
        match self {
            Self::Float => "f32",
            Self::Q8 => "int8",
            Self::Binary => "bin",
        }
    }

    pub(super) fn from_byte(value: u8) -> io::Result<Self> {
        match value {
            0 => Ok(Self::Float),
            1 => Ok(Self::Q8),
            2 => Ok(Self::Binary),
            _ => Err(corrupt()),
        }
    }

    pub(super) fn bytes(self, dim: usize) -> usize {
        match self {
            Self::Float => dim * 4,
            Self::Q8 => dim,
            Self::Binary => dim.div_ceil(64) * 8,
        }
    }

    pub(super) fn encode(self, values: &[f32]) -> io::Result<Embedding<'static>> {
        if values.iter().any(|v| !v.is_finite()) {
            return Err(invalid("ERR invalid vector specification"));
        }
        let mut l2 = values.iter().map(|x| x * x).sum::<f32>().sqrt();
        if !l2.is_finite() {
            return Err(invalid("ERR vector magnitude out of range"));
        }
        if l2 == 0.0 {
            l2 = 1.0;
        }
        let mut range = 0.0f32;
        let data = match self {
            Self::Float => values.iter().flat_map(|x| (x / l2).to_le_bytes()).collect(),
            Self::Q8 => {
                for x in values {
                    range = range.max((x / l2).abs());
                }
                values
                    .iter()
                    .map(|x| ((x / l2 * (127.0 / range)).round() as i8) as u8)
                    .collect()
            }
            Self::Binary => {
                let mut bytes = vec![0; self.bytes(values.len())];
                for (i, &x) in values.iter().enumerate() {
                    if x > 0.0 {
                        bytes[i / 8] |= 1 << (i % 8);
                    }
                }
                bytes
            }
        };
        Ok(Embedding {
            data: Cow::Owned(data),
            l2,
            range,
        })
    }

    pub(super) fn similarity(self, dim: usize, a: &Embedding<'_>, b: &Embedding<'_>) -> f32 {
        let cosine = match self {
            Self::Float => a
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .zip(b.data.as_chunks::<4>().0)
                .map(|(&x, &y)| f32::from_le_bytes(x) * f32::from_le_bytes(y))
                .sum(),
            Self::Q8 => {
                let dot = a
                    .data
                    .iter()
                    .zip(b.data.iter())
                    .map(|(&x, &y)| i64::from(x as i8) * i64::from(y as i8))
                    .sum::<i64>();
                dot as f32 * ((a.range / 127.0) * (b.range / 127.0))
            }
            Self::Binary => {
                let hamming = a
                    .data
                    .iter()
                    .zip(b.data.iter())
                    .map(|(&x, &y)| (x ^ y).count_ones())
                    .sum::<u32>();
                return 1.0 - hamming as f32 / dim as f32;
            }
        };
        (0.5 + 0.5 * cosine).clamp(0.0, 1.0)
    }

    pub(super) fn decode(self, dim: usize, value: &Embedding<'_>) -> Vec<f32> {
        match self {
            Self::Float => value
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&x| f32::from_le_bytes(x) * value.l2)
                .collect(),
            Self::Q8 => value
                .data
                .iter()
                .map(|&x| (f32::from(x as i8) * value.range / 127.0) * value.l2)
                .collect(),
            Self::Binary => (0..dim)
                .map(|i| {
                    if value.data[i / 8] & (1 << (i % 8)) != 0 {
                        1.0
                    } else {
                        -1.0
                    }
                })
                .collect(),
        }
    }
}

pub(super) struct Embedding<'a> {
    pub data: Cow<'a, [u8]>,
    pub l2: f32,
    pub range: f32,
}

/// The leading Hadamard rows used by Redis REDUCE. The weights can be
/// regenerated from their indices without allocating a projection matrix.
pub(super) fn project(values: &[f32], dim: usize) -> Vec<f32> {
    let scale = 1.0 / (values.len() as f32).sqrt();
    if dim < 8 {
        return (0..dim)
            .map(|i| {
                values
                    .iter()
                    .enumerate()
                    .map(|(j, &x)| {
                        if (i & j).count_ones().is_multiple_of(2) {
                            x * scale
                        } else {
                            -x * scale
                        }
                    })
                    .sum()
            })
            .collect();
    }
    // The fast Walsh-Hadamard transform computes all requested rows in
    // O(n log n). Zero padding preserves the non-power-of-two projection.
    let mut out = vec![0.0; values.len().next_power_of_two()];
    for (target, &value) in out.iter_mut().zip(values) {
        *target = value * scale;
    }
    let mut stride = 1;
    while stride < out.len() {
        for group in out.chunks_exact_mut(stride * 2) {
            let (left, right) = group.split_at_mut(stride);
            for (a, b) in left.iter_mut().zip(right) {
                (*a, *b) = (*a + *b, *a - *b);
            }
        }
        stride *= 2;
    }
    out.truncate(dim);
    out
}
