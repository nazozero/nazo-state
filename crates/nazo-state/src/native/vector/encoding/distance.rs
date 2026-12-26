//! Preserve float accumulation and reduction order using safe Rust arithmetic.
//! Runtime selection follows the reference's CPU lanes. This is independent
//! of whether the compiler vectorizes the loops; all loads remain checked.
#[inline(always)]
pub(super) fn scaled_q8(dot: f32, scale: f32, dim: usize) -> f32 {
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

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn lanes(dim: usize) -> Option<Dot> {
    if dim >= 16 {
        let wide = std::is_x86_feature_detected!("avx512f")
            && std::is_x86_feature_detected!("avx512bw")
            && std::is_x86_feature_detected!("fma");
        let pair = std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma");
        if wide || pair {
            return Some(Dot(wide));
        }
    }
    None
}

// Dispatch once for the entire flat scan. Use the same fused lanes and reduction as
// individual scores, including for queries with a scalar tail.
pub(in crate::native::vector) fn scan_float(
    query: &[u8],
    blocks: &[Vec<u8>],
    mut visit: impl FnMut(f32),
) {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if let Some(dot) = lanes(query.len() / 4) {
        struct Scan<F>(Dot, F);
        impl<A: diskann_wide::Architecture, F: FnMut(f32)>
            diskann_wide::arch::Target2<A, (), &[[u8; 4]], &[Vec<u8>]> for Scan<F>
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
        return diskann_wide::arch::dispatch2(Scan(dot, visit), query.as_chunks::<4>().0, blocks);
    }
    for block in blocks {
        for row in block.chunks_exact(query.len()) {
            visit(1.0 - dot(query, row));
        }
    }
}

pub(super) fn dot(a: &[u8], b: &[u8]) -> f32 {
    debug_assert_eq!(a.len(), b.len());
    let a = a.as_chunks::<4>().0;
    let b = b.as_chunks::<4>().0;
    let dim = a.len();
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if let Some(dot) = lanes(dim) {
        return diskann_wide::arch::dispatch2(dot, a, b);
    }
    let product = |i| f32::from_le_bytes(a[i]) * f32::from_le_bytes(b[i]);
    let (mut first, mut second) = (0.0_f32, 0.0_f32);
    let mut i = 0;
    while i + 7 < dim {
        first += product(i) + product(i + 1) + product(i + 2) + product(i + 3);
        second += product(i + 4) + product(i + 5) + product(i + 6) + product(i + 7);
        i += 8;
    }
    while i < dim {
        first += product(i);
        i += 1;
    }
    first + second
}

// Use DiskANN's safe runtime CPU dispatch. The protocol fixes both the
// sixteen accumulation lanes and the final horizontal reduction order.
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[derive(Clone, Copy)]
struct Dot(bool);

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
impl<A: diskann_wide::Architecture> diskann_wide::arch::Target2<A, f32, &[[u8; 4]], &[[u8; 4]]>
    for Dot
{
    #[inline(always)]
    fn run(self, arch: A, a: &[[u8; 4]], b: &[[u8; 4]]) -> f32 {
        use diskann_wide::{SIMDMulAdd, SIMDVector};
        let wide = self.0;
        let (aa, tail_a) = a.as_chunks::<16>();
        let (bb, tail_b) = b.as_chunks::<16>();
        let mut acc = A::f32x16::splat(arch, 0.0);
        for (x, y) in aa.iter().zip(bb) {
            let x = A::f32x16::from_array(arch, x.map(f32::from_le_bytes));
            let y = A::f32x16::from_array(arch, y.map(f32::from_le_bytes));
            acc = x.mul_add_simd(y, acc);
        }
        let lanes = acc.to_array();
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
