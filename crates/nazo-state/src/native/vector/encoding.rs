use super::{corrupt, invalid};
use crate::native::ann::distance;
pub(super) use distance::scan_float;
use std::{borrow::Cow, io};

#[inline(always)]
fn scaled_q8(dot: f32, scale: f32, dim: usize) -> f32 {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if (dim >= 64
        && std::is_x86_feature_detected!("avx512f")
        && std::is_x86_feature_detected!("avx512bw")
        || dim >= 32 && std::is_x86_feature_detected!("avx2"))
        && std::is_x86_feature_detected!("fma")
    {
        // The reference's FMA-enabled vector kernels contract this final
        // multiply/subtract, while their scalar fallback rounds twice.
        return (-dot).mul_add(scale, 1.0);
    }
    let _ = dim;
    1.0 - dot * scale
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Quantization {
    Float,
    #[default]
    Q8,
    Binary,
}

// VNNI multiplies unsigned by signed bytes. Bias each stored byte by
// 128 and subtract the same query-dependent correction from every dot.
// Up to 65536 products (including the bias) fit in a signed accumulator.
pub(super) fn q8_correction<A: diskann_wide::Architecture>(_: A, query: &[u8]) -> Option<i32> {
    #[cfg(target_arch = "x86_64")]
    if A::level() == <diskann_wide::arch::x86_64::V4 as diskann_wide::Architecture>::level()
        && query.len() <= 65536
        && query.len() >= 64
    {
        return Some(
            128 * query
                .as_chunks::<64>()
                .0
                .as_flattened()
                .iter()
                .map(|&x| i32::from(x as i8))
                .sum::<i32>(),
        );
    }
    let _ = query;
    None
}

#[inline(always)]
pub(super) fn packed_q8_dot<A: diskann_wide::Architecture>(
    arch: A,
    query: &[u8],
    row: &[u8],
    bias: i32,
) -> f32 {
    use diskann_wide::{SIMDDotProduct, SIMDSumTree, SIMDVector};
    let mut acc = A::i32x16::splat(arch, 0);
    for (q, r) in query
        .as_chunks::<64>()
        .0
        .iter()
        .zip(row.as_chunks::<64>().0)
    {
        let q = A::i8x64::from_array(arch, q.map(|x| x as i8));
        let r = A::u8x64::from_array(arch, r.map(|x| x ^ 128));
        acc = acc.dot_simd(r, q);
    }
    let tail = query.len() / 64 * 64;
    let extra = query[tail..]
        .iter()
        .zip(&row[tail..])
        .map(|(&a, &b)| i32::from(a as i8) * i32::from(b as i8))
        .sum::<i32>();
    (acc.sum_tree() - bias + extra) as f32
}

#[inline(always)]
pub(super) fn q8_dot(a: &[u8], b: &[u8]) -> f32 {
    // 2^16 products of signed bytes fit in i32. Widen only the
    // partial sums so that SIMD lanes need not multiply i64s.
    a.chunks(65536)
        .zip(b.chunks(65536))
        .map(|(x, y)| {
            i64::from(
                x.iter()
                    .zip(y)
                    .map(|(&a, &b)| i32::from(a as i8) * i32::from(b as i8))
                    .sum::<i32>(),
            )
        })
        .sum::<i64>() as f32
}

#[inline(always)]
pub(super) fn q8_distance(dot: f32, a: f32, b: f32, dim: usize) -> f32 {
    scaled_q8(dot, (a / 127.0) * (b / 127.0), dim).clamp(0.0, 2.0)
}

#[inline]
fn binary_distance(hamming: f32, dim: usize) -> f32 {
    hamming * 2.0 / dim as f32
}

pub(super) fn binary_similarity(hamming: f32, dim: usize) -> f32 {
    (1.0 - f64::from(binary_distance(hamming, dim)) / 2.0) as f32
}

impl Quantization {
    pub fn name(self) -> &'static str {
        match self {
            Self::Float => "f32",
            Self::Q8 => "int8",
            Self::Binary => "bin",
        }
    }

    pub(crate) fn from_byte(value: u8) -> io::Result<Self> {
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
        let l2 = norm(values)?;
        let mut range = 0.0f32;
        let data = match self {
            Self::Float => values
                .iter()
                .map(|x| (x / l2).to_le_bytes())
                .collect::<Vec<_>>()
                .into_flattened(),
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
                    if x / l2 > 0.0 {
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

    #[inline(always)]
    pub(super) fn distance(self, dim: usize, a: &Embedding<'_>, b: &Embedding<'_>) -> f32 {
        match self {
            Self::Float => 1.0 - distance::dot(&a.data, &b.data),
            Self::Q8 => q8_distance(q8_dot(&a.data, &b.data), a.range, b.range, dim),
            Self::Binary => {
                // BIN rows are padded to whole words by bytes().
                let hamming = a
                    .data
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .zip(b.data.as_chunks::<8>().0)
                    .map(|(&x, &y)| (u64::from_ne_bytes(x) ^ u64::from_ne_bytes(y)).count_ones())
                    .sum::<u32>();
                binary_distance(hamming as f32, dim)
            }
        }
    }

    pub(super) fn similarity(self, dim: usize, a: &Embedding<'_>, b: &Embedding<'_>) -> f32 {
        (1.0_f64 - f64::from(self.distance(dim, a, b)) / 2.0) as f32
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

pub(super) fn norm(values: &[f32]) -> io::Result<f32> {
    let mut squares = 0.0_f32;
    let (chunks, remainder) = values.as_chunks::<4>();
    for x in chunks {
        squares += x[0] * x[0] + x[1] * x[1] + x[2] * x[2] + x[3] * x[3];
    }
    for &x in remainder {
        squares += x * x;
    }
    let mut l2 = squares.sqrt();
    if !l2.is_finite() {
        // A non-finite component always propagates through the sum of squares.
        if values.iter().any(|v| !v.is_finite()) {
            return Err(invalid("ERR invalid vector specification"));
        }
        return Err(invalid("ERR vector magnitude out of range"));
    }
    if l2 == 0.0 {
        l2 = 1.0;
    }
    Ok(l2)
}

pub(crate) struct Embedding<'a> {
    pub data: Cow<'a, [u8]>,
    pub l2: f32,
    pub range: f32,
}

/// The leading Hadamard rows used by Redis REDUCE. The weights can be
/// regenerated from their indices without allocating a projection matrix.
pub(super) fn project(values: &[f32], dim: usize) -> Vec<f32> {
    project_with(values, dim, None)
}

pub(super) fn project_with(values: &[f32], dim: usize, matrix: Option<&[u8]>) -> Vec<f32> {
    // Redis stores the float coefficients and accumulates each row in order.
    // A Walsh transform re-associates those sums and changes VEMB RAW and the
    // results of subsequent inserts after an RDB round trip.
    let scale = (1.0 / (values.len() as f64).sqrt()) as f32;
    (0..dim)
        .map(|i| {
            let mut sum = 0.0_f32;
            for (j, &x) in values.iter().enumerate() {
                let coefficient = matrix.map_or_else(
                    || {
                        if (i & j).count_ones().is_multiple_of(2) {
                            scale
                        } else {
                            -scale
                        }
                    },
                    |matrix| {
                        let offset = (i * values.len() + j) * 4;
                        f32::from_le_bytes(matrix[offset..offset + 4].try_into().unwrap())
                    },
                );
                sum += coefficient * x;
            }
            sum
        })
        .collect()
}
