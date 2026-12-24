use super::*;

#[test]
fn sample_bounds_precede_copy_and_use_actual_work() {
    let mut rng = Random(17);
    let limits = Some(SampleLimits {
        work: 2,
        bytes: 10,
        items: 2,
    });
    let mut sample = Reservoir::new(1, 1, limits);
    sample.visit::<true>(&mut rng, 1, || 1).unwrap();
    sample.visit::<true>(&mut rng, 1, || 2).unwrap();
    assert!(
        sample
            .visit::<true>(&mut rng, 1, || panic!("work must precede copy"))
            .is_err()
    );
    let mut sample = Reservoir::new(
        2,
        1,
        Some(SampleLimits {
            work: 8,
            bytes: 5,
            items: 2,
        }),
    );
    sample.visit::<true>(&mut rng, 4, || 1).unwrap();
    assert!(
        sample
            .visit::<true>(&mut rng, 4, || panic!("byte limit must precede copy"))
            .is_err()
    );
    let mut sample = Reservoir::new(-3, 1, limits);
    assert!(sample.visit::<true>(&mut rng, 1, || 1).is_err());
}

#[test]
fn reservoir_preserves_replacement_distribution_and_unique_draws() {
    let mut duplicates = 0;
    let mut counts = [0usize; 64];
    for seed in 1..=4096u64 {
        // Fixed shuffled seed stream; test a mathematical invariant without
        // depending on time or an operating system RNG.
        let mut rng = Random(seed.wrapping_mul(0x9e3779b97f4a7c15) | 1);
        for requested in [2, -2] {
            let mut sample = Reservoir::new(requested, 1, None);
            for row in 0..64 {
                sample.visit::<false>(&mut rng, 0, || row).unwrap();
            }
            assert_eq!(sample.values.len(), 2);
            let (values, draws) = sample.finish(&mut rng).unwrap();
            let x = values[draws[0]];
            let y = values[draws[1]];
            if requested > 0 {
                assert_ne!(x, y);
            } else {
                duplicates += usize::from(x == y);
                counts[x] += 1;
            }
        }
    }
    // Full-population replacement gives ~1/64 equality probability, not
    // the 1/2 probability of drawing twice from a two-member reservoir.
    assert!((20..180).contains(&duplicates), "duplicates={duplicates}");
    assert!(counts.into_iter().all(|n| (20..125).contains(&n)));
}

#[cfg(feature = "lua")]
#[test]
fn scan_page_respects_supplied_reply_limits_before_copy() {
    let mut page = ScanPage::new(Some(crate::commands::ReplyLimits {
        nodes: 5,
        value_bytes: 3,
        frame_bytes: 75,
    }));
    assert!(page.push(b"four").is_err());
    assert!(page.bytes.is_empty());
    page.push(b"abc").unwrap();
    assert!(page.push(b"d").is_err());
    assert_eq!(page.items().collect::<Vec<_>>(), [b"abc".as_slice()]);
    let mut unlimited = ScanPage::new(None);
    unlimited.push(b"four").unwrap();
    unlimited.push(b"d").unwrap();
    assert_eq!(unlimited.items().count(), 2);
}
