//! Independent finite arithmetic audit of two exact deadline certificates.
//! This is a theorem screen, not a storage engine or a performance experiment.
//! Toolchain: Rust 1.100.0, Edition 2024; standard library only; no unsafe.
//!
//! Reproduce:
//! /home/agent/.cargo/bin/rustc +1.100.0 --edition=2024 -O moment_audit.rs -o moment_audit
//! ./moment_audit

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Moments {
    n: i128,
    sum: i128,
    squares: i128,
}

fn moments(values: &[i128]) -> Moments {
    Moments {
        n: values.len() as i128,
        sum: values.iter().sum(),
        squares: values.iter().map(|x| x * x).sum(),
    }
}

fn real_discriminant(s: Moments, h: i128) -> i128 {
    s.sum * s.sum - (s.n - 1) * s.squares - 2 * s.sum * h + s.n * h * h
}

fn integer_threshold(s: Moments, h: i128) -> i128 {
    let m = s.n - 1;
    let q = (s.sum - h).div_euclid(m);
    let r = (s.sum - h).rem_euclid(m);
    h * h + m * q * q + r * (2 * q + 1)
}

#[derive(Default)]
struct Counts {
    vectors: u64,
    guarded_cases: u64,
    real_acceptances: u64,
    integer_acceptances: u64,
    sharp_minimizers: u64,
}

fn check_vector(values: &[i128], counts: &mut Counts) {
    counts.vectors += 1;
    let s = moments(values);
    for h in -2_i128..=5 {
        if s.sum <= s.n * h {
            continue;
        }
        counts.guarded_cases += 1;
        let all_live = values.iter().all(|&x| x > h);
        let real_accept = real_discriminant(s, h) > 0;
        let bound = integer_threshold(s, h);
        let integer_accept = s.squares < bound;
        assert!(
            !real_accept || all_live,
            "real false acceptance: {values:?}, h={h}"
        );
        assert!(
            !integer_accept || all_live,
            "integer false acceptance: {values:?}, h={h}"
        );
        // The exact proof below explains why this is universal for n <= 8,
        // rather than merely an observation about this enumeration domain.
        assert_eq!(real_accept, integer_accept, "unexpected n<=8 gain");
        counts.real_acceptances += u64::from(real_accept);
        counts.integer_acceptances += u64::from(integer_accept);

        let m = s.n - 1;
        let q = (s.sum - h).div_euclid(m);
        let r = (s.sum - h).rem_euclid(m);
        let mut minimizer = vec![h];
        for j in 0..m {
            minimizer.push(q + i128::from(j < r));
        }
        let extremal = moments(&minimizer);
        assert_eq!(extremal.n, s.n);
        assert_eq!(extremal.sum, s.sum);
        assert_eq!(extremal.squares, bound);
        assert!(minimizer.iter().any(|&x| x <= h));
        counts.sharp_minimizers += 1;

        // Check translation to threshold zero, including negative original
        // coordinates. Euclidean division matters for the original formula.
        let centered: Vec<i128> = values.iter().map(|&x| x - h).collect();
        let centered_moments = moments(&centered);
        assert_eq!(
            real_discriminant(s, h),
            real_discriminant(centered_moments, 0)
        );
        assert_eq!(
            bound - 2 * h * s.sum + s.n * h * h,
            integer_threshold(centered_moments, 0),
        );
    }
}

fn enumerate(n: usize, minimum: i128, values: &mut Vec<i128>, counts: &mut Counts) {
    if values.len() == n {
        check_vector(values, counts);
        return;
    }
    for value in minimum..=6 {
        values.push(value);
        enumerate(n, value, values, counts);
        values.pop();
    }
}

fn main() {
    let mut counts = Counts::default();
    for n in 2..=8 {
        enumerate(n, -2, &mut Vec::with_capacity(n), &mut counts);
    }

    // For m=n-1<=7 every residue has g_m(T)-T^2/m<2.
    // Realizable square sums and g_m(T) have the same parity, so there
    // is no realizable square sum between the two strict thresholds.
    for m in 1_i128..=7 {
        for r in 0..m {
            assert!(r * (m - r) < 2 * m);
        }
    }

    let first_gain = [1, 1, 1, 1, 1, 1, 2, 2, 2];
    let gain_moments = moments(&first_gain);
    assert_eq!(
        gain_moments,
        Moments {
            n: 9,
            sum: 12,
            squares: 18
        }
    );
    assert!(first_gain.iter().all(|&x| x > 0));
    assert_eq!(real_discriminant(gain_moments, 0), 0);
    assert_eq!(integer_threshold(gain_moments, 0), 20);

    let live = [3, 3, 6];
    let expired = [2, 5, 5];
    assert_eq!(moments(&live), moments(&expired));
    assert!(live.iter().all(|&x| x > 2));
    assert!(expired.iter().any(|&x| x <= 2));
    assert_eq!(
        moments(&live),
        Moments {
            n: 3,
            sum: 12,
            squares: 54
        }
    );

    // The mean guard is necessary for both certificates.
    let guard_witness = moments(&[0, 0]);
    assert!(real_discriminant(guard_witness, 10) > 0);
    assert!(guard_witness.squares < integer_threshold(guard_witness, 10));
    assert!(guard_witness.sum <= guard_witness.n * 10);

    // Sharp threshold is not a complete classifier for feasible (n,S,Q).
    // At n=3,S=7,Q=27, the threshold is 25, yet every integral realization
    // is safe at h=0. Q=27 implies every coordinate lies in [-5,5].
    let incomplete = moments(&[1, 1, 5]);
    assert_eq!(integer_threshold(incomplete, 0), 25);
    let mut realizations = 0_u64;
    for a in -5_i128..=5 {
        for b in -5_i128..=5 {
            for c in -5_i128..=5 {
                let v = [a, b, c];
                if moments(&v) == incomplete {
                    realizations += 1;
                    assert!(v.iter().all(|&x| x > 0));
                }
            }
        }
    }
    assert_eq!(realizations, 3);

    println!("{{");
    println!("  \"kind\": \"finite mathematical arithmetic audit; not a hardware experiment\",");
    println!(
        "  \"domain\": {{\"n_min\": 2, \"n_max\": 8, \"coordinate_min\": -2, \"coordinate_max\": 6, \"threshold_min\": -2, \"threshold_max\": 5, \"sorted_vectors\": true}},"
    );
    println!("  \"vectors\": {},", counts.vectors);
    println!("  \"cases_with_S_gt_nh\": {},", counts.guarded_cases);
    println!("  \"real_acceptances\": {},", counts.real_acceptances);
    println!("  \"integer_acceptances\": {},", counts.integer_acceptances);
    println!(
        "  \"attaining_minimizers_checked\": {},",
        counts.sharp_minimizers
    );
    println!("  \"false_acceptances\": 0,");
    println!("  \"n_le_8_disagreements\": 0,");
    println!(
        "  \"n_9_gain_witness\": {{\"values\": [1,1,1,1,1,1,2,2,2], \"h\": 0, \"S\": 12, \"Q\": 18, \"real_discriminant\": 0, \"integer_threshold\": 20}},"
    );
    println!(
        "  \"collision\": {{\"live\": [3,3,6], \"expired\": [2,5,5], \"h\": 2, \"n\": 3, \"S\": 12, \"Q\": 54}},"
    );
    println!(
        "  \"incomplete_classifier_witness\": {{\"values\": [1,1,5], \"h\": 0, \"S\": 7, \"Q\": 27, \"integer_threshold\": 25, \"integral_realizations_all_live\": {realizations}}},"
    );
    println!("  \"all_assertions_passed\": true");
    println!("}}");
}
