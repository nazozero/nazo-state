//! Vector Sets reduce sixteen fused partial sums per row. Search instead
//! assigns one document point to each lane, preserving its left-to-right
//! f32 additions and separate rounding of multiplication and addition.
use diskann_wide::{Architecture, SIMDMulAdd, SIMDVector};

#[inline(always)]
fn accumulate<A: Architecture, const FUSED: bool, const L2: bool>(
    arch: A,
    pairs: impl Iterator<Item = (A::f32x16, A::f32x16)>,
) -> [f32; 16] {
    let mut sum = A::f32x16::splat(arch, 0.);
    for (x, y) in pairs {
        if L2 {
            let d = x - y;
            sum = sum + d * d;
        } else if FUSED {
            sum = x.mul_add_simd(y, sum);
        } else {
            sum = sum + x * y;
        }
    }
    sum.to_array()
}

// Sparse hits and DiskANN reranking have only a single row at a time.
// Compute products in parallel, then add in protocol order (including tails).
#[cfg(feature = "search")]
pub(in crate::native) fn ordered_f32(
    pairs: impl ExactSizeIterator<Item = (f32, f32)>,
    l2: bool,
) -> f32 {
    struct Row<I>(I, bool);
    impl<A: Architecture, I: ExactSizeIterator<Item = (f32, f32)>>
        diskann_wide::arch::Target<A, f32> for Row<I>
    {
        #[inline(always)]
        fn run(self, arch: A) -> f32 {
            let Row(mut pairs, l2) = self;
            let mut sum = -0.0;
            while pairs.len() >= 16 {
                let block: [_; 16] = std::array::from_fn(|_| pairs.next().unwrap());
                let x = A::f32x16::from_array(arch, block.map(|p| p.0));
                let y = A::f32x16::from_array(arch, block.map(|p| p.1));
                let terms = if l2 {
                    let d = x - y;
                    d * d
                } else {
                    x * y
                };
                for term in terms.to_array() {
                    sum += term;
                }
            }
            for (x, y) in pairs {
                sum += if l2 { (x - y) * (x - y) } else { x * y };
            }
            if l2 { sum } else { 1. - sum }
        }
    }
    diskann_wide::arch::dispatch(Row(pairs, l2))
}

// diskann-wide has no f64 lanes. Fixed independent products let LLVM
// vectorize them without reassociating the f64 reduction.
#[cfg(feature = "search")]
pub(in crate::native) fn ordered_f64(a: &[f64], b: &[f64], l2: bool) -> f64 {
    let term = |x: f64, y: f64| if l2 { (x - y) * (x - y) } else { x * y };
    let (a, ta) = a.as_chunks::<8>();
    let (b, tb) = b.as_chunks::<8>();
    let mut sum = -0.0;
    for (x, y) in a.iter().zip(b) {
        let terms: [_; 8] = std::array::from_fn(|i| term(x[i], y[i]));
        for value in terms {
            sum += value;
        }
    }
    for (&x, &y) in ta.iter().zip(tb) {
        sum += term(x, y);
    }
    if l2 { sum } else { 1. - sum }
}

#[cfg(feature = "search")]
pub(in crate::native) fn scan_columns(
    query: &[f32],
    blocks: &[Vec<[f32; 16]>],
    masks: &[u16],
    l2: bool,
    visit: impl FnMut(usize, [f32; 16], u16) -> std::io::Result<()>,
) -> std::io::Result<()> {
    struct Scan<'a, F, const FILTERED: bool>(bool, F, &'a [u16]);
    impl<
        A: Architecture,
        const FILTERED: bool,
        F: FnMut(usize, [f32; 16], u16) -> std::io::Result<()>,
    > diskann_wide::arch::Target2<A, std::io::Result<()>, &[f32], &[Vec<[f32; 16]>]>
        for Scan<'_, F, FILTERED>
    {
        #[inline(always)]
        fn run(mut self, arch: A, query: &[f32], blocks: &[Vec<[f32; 16]>]) -> std::io::Result<()> {
            for (i, block) in blocks.iter().enumerate() {
                let mask = if FILTERED { self.2[i] } else { u16::MAX };
                if mask == 0 {
                    continue;
                }
                let pairs = query
                    .iter()
                    .zip(block)
                    .map(|(&x, &y)| (A::f32x16::splat(arch, x), A::f32x16::from_array(arch, y)));
                let scores = if self.0 {
                    accumulate::<A, false, true>(arch, pairs)
                } else {
                    accumulate::<A, false, false>(arch, pairs).map(|v| 1. - v)
                };
                (self.1)(i * 16, scores, mask)?;
            }
            Ok(())
        }
    }
    if masks.is_empty() {
        diskann_wide::arch::dispatch2(Scan::<_, false>(l2, visit, masks), query, blocks)
    } else {
        diskann_wide::arch::dispatch2(Scan::<_, true>(l2, visit, masks), query, blocks)
    }
}

#[cfg(feature = "vector")]
fn lanes(dim: usize) -> Option<Dot> {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if dim >= 16 {
        let wide = std::is_x86_feature_detected!("avx512f")
            && std::is_x86_feature_detected!("avx512bw")
            && std::is_x86_feature_detected!("fma");
        let pair = std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma");
        if wide || pair {
            return Some(Dot(wide));
        }
    }
    let _ = dim;
    None
}

// Dispatch once for the entire flat scan. Use the same fused lanes and reduction as
// individual scores, including for queries with a scalar tail.
#[cfg(feature = "vector")]
pub(in crate::native) fn scan_float(query: &[u8], blocks: &[Vec<u8>], visit: impl FnMut(f32)) {
    struct Scan<D, F>(D, F);
    impl<
        A: Architecture,
        D: Copy + for<'a, 'b> diskann_wide::arch::Target2<A, f32, &'a [[u8; 4]], &'b [[u8; 4]]>,
        F: FnMut(f32),
    > diskann_wide::arch::Target2<A, (), &[[u8; 4]], &[Vec<u8>]> for Scan<D, F>
    {
        #[inline(always)]
        fn run(mut self, arch: A, query: &[[u8; 4]], blocks: &[Vec<u8>]) {
            for block in blocks {
                for row in block.as_chunks::<4>().0.chunks_exact(query.len()) {
                    (self.1)(1.0 - self.0.run(arch, query, row));
                }
            }
        }
    }
    let query = query.as_chunks::<4>().0;
    match lanes(query.len()) {
        Some(dot) => diskann_wide::arch::dispatch2(Scan(dot, visit), query, blocks),
        None => diskann_wide::arch::dispatch2(Scan(Portable, visit), query, blocks),
    }
}

#[cfg(feature = "vector")]
pub(in crate::native) fn dot(a: &[u8], b: &[u8]) -> f32 {
    debug_assert_eq!(a.len(), b.len());
    let a = a.as_chunks::<4>().0;
    let b = b.as_chunks::<4>().0;
    match lanes(a.len()) {
        Some(dot) => diskann_wide::arch::dispatch2(dot, a, b),
        None => diskann_wide::arch::dispatch2(Portable, a, b),
    }
}

// Use DiskANN's safe runtime CPU dispatch. The protocol fixes both the
// sixteen accumulation lanes and the final horizontal reduction order.
#[cfg(feature = "vector")]
#[derive(Clone, Copy)]
struct Dot(bool);

#[cfg(feature = "vector")]
impl<A: diskann_wide::Architecture> diskann_wide::arch::Target2<A, f32, &[[u8; 4]], &[[u8; 4]]>
    for Dot
{
    #[inline(always)]
    fn run(self, arch: A, a: &[[u8; 4]], b: &[[u8; 4]]) -> f32 {
        let wide = self.0;
        let (aa, tail_a) = a.as_chunks::<16>();
        let (bb, tail_b) = b.as_chunks::<16>();
        let lanes = accumulate::<A, true, false>(
            arch,
            aa.iter().zip(bb).map(|(x, y)| {
                (
                    A::f32x16::from_array(arch, x.map(f32::from_le_bytes)),
                    A::f32x16::from_array(arch, y.map(f32::from_le_bytes)),
                )
            }),
        );
        let halves: [f32; 8] = std::array::from_fn(|lane| lanes[lane + 8] + lanes[lane]);
        let quarters: [f32; 4] = std::array::from_fn(|lane| halves[lane + 4] + halves[lane]);
        let mut dot = if wide {
            (quarters[0] + quarters[2]) + (quarters[1] + quarters[3])
        } else {
            (quarters[0] + quarters[1]) + (quarters[2] + quarters[3])
        };
        for (&x, &y) in tail_a.iter().zip(tail_b) {
            dot = f32::from_le_bytes(x).mul_add(f32::from_le_bytes(y), dot);
        }
        dot
    }
}

#[cfg(feature = "vector")]
#[derive(Clone, Copy)]
struct Portable;
#[cfg(feature = "vector")]
impl<A: Architecture> diskann_wide::arch::Target2<A, f32, &[[u8; 4]], &[[u8; 4]]> for Portable {
    #[inline(always)]
    fn run(self, arch: A, a: &[[u8; 4]], b: &[[u8; 4]]) -> f32 {
        // The portable score groups each eight products in two sums.
        let (aa, ta) = a.as_chunks::<8>();
        let (bb, tb) = b.as_chunks::<8>();
        let (mut lo, mut hi) = (0.0, 0.0);
        for (x, y) in aa.iter().zip(bb) {
            let x = A::f32x8::from_array(arch, x.map(f32::from_le_bytes));
            let y = A::f32x8::from_array(arch, y.map(f32::from_le_bytes));
            let p = (x * y).to_array();
            lo += p[0] + p[1] + p[2] + p[3];
            hi += p[4] + p[5] + p[6] + p[7];
        }
        for (&x, &y) in ta.iter().zip(tb) {
            lo += f32::from_le_bytes(x) * f32::from_le_bytes(y);
        }
        lo + hi
    }
}
