use super::super::Sketch;
use super::*;

// Frozen scalar algorithm from 3207c15d. This deliberately recalculates the
// probability for every observation, independently of the production cache.
fn reference_add(sketch: &mut TopK<'_>, item: &[u8], amount: u32) -> Option<Vec<u8>> {
    let fingerprint = hash32(item, 1919);
    let mut maximum = 0;
    for row in 0..sketch.depth {
        let at = row as usize * sketch.width as usize + (hash32(item, row) % sketch.width) as usize;
        let (mut fp, mut count) = sketch.bucket(at);
        if count == 0 || fp == fingerprint {
            fp = fingerprint;
            count = count.wrapping_add(amount);
            maximum = maximum.max(count);
        } else {
            for remaining in (1..=amount).rev() {
                let likelihood = if count < 256 {
                    sketch.decay.powf(f64::from(count))
                } else {
                    sketch.decay.powf(255.).powf(f64::from(count / 255))
                        * sketch.decay.powf(f64::from(count % 255))
                };
                if sketch.random() < likelihood {
                    count -= 1;
                    if count == 0 {
                        fp = fingerprint;
                        count = remaining;
                        maximum = maximum.max(count);
                        break;
                    }
                }
            }
        }
        sketch.set_bucket(at, fp, count);
    }
    if maximum < sketch.heap[0].count {
        return None;
    }
    if let Some(at) = sketch.find(item, fingerprint) {
        sketch.heap[at].count = maximum;
        sketch.restore_heap(at);
        None
    } else {
        let old = sketch.heap[0].item.take().map(Cow::into_owned);
        sketch.heap[0] = TopKMember {
            item: Some(Cow::Owned(item.to_vec())),
            fingerprint,
            count: maximum,
        };
        sketch.restore_heap(0);
        old
    }
}

fn encoded(sketch: &TopK<'_>) -> Vec<u8> {
    let mut bytes = vec![crate::native::ESC, b'K'];
    sketch.encode(&mut bytes).unwrap();
    bytes
}

fn compare_stream(initial: TopK<'_>, observations: &[(&[u8], u32)]) {
    let raw = encoded(&initial);
    let Sketch::TopK(mut reference) = Sketch::open(&raw).unwrap() else {
        unreachable!()
    };
    let Sketch::TopK(mut candidate) = Sketch::open(&raw).unwrap() else {
        unreachable!()
    };
    for (step, &(item, amount)) in observations.iter().enumerate() {
        assert_eq!(
            candidate.add(item, amount),
            reference_add(&mut reference, item, amount),
            "eviction differs at step {step}, decay {:?}, amount {amount}",
            initial.decay,
        );
        assert_eq!(
            encoded(&candidate),
            encoded(&reference),
            "complete state (including RNG) differs at step {step}, decay {:?}, amount {amount}",
            initial.decay,
        );
        assert_eq!(candidate.list(), reference.list());
    }
}

#[test]
fn decay_cache_preserves_seeded_state_and_evictions() {
    // Width one forces collisions; wider sketches exercise independent row
    // outcomes. Counts straddle both the probability-expression boundary
    // and replacement boundary. Tiny decays include subnormal underflow.
    for decay in [
        1.,
        0.999_999,
        0.99,
        0.9,
        0.5,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
    ] {
        for (k, width, depth) in [(1, 1, 1), (8, 1, 3), (8, 7, 5)] {
            for count in [0, 1, 254, 255, 256, 257, 1024, 65535, u32::MAX] {
                for seed in [0, 1, 0x0123_4567_89ab_cdef, u64::MAX] {
                    let mut initial = TopK::new(k, width, depth, decay).unwrap();
                    initial.set_seed(seed);
                    initial.add(b"resident", count);
                    compare_stream(
                        initial,
                        &[
                            (b"resident", 0),
                            (b"challenger", 0),
                            (b"challenger", 1),
                            (b"other", 2),
                            (b"challenger", 257),
                            (b"resident", 17),
                            (b"", 0),
                            (b"a\0b", 5),
                        ],
                    );
                }
            }
        }
    }
}

#[test]
fn decay_cache_preserves_large_increment_rng_continuation() {
    for (decay, count) in [(0.9, 256), (0.99, 1024), (0.999_999, 65535), (1., 65535)] {
        let mut initial = TopK::new(4, 1, 3, decay).unwrap();
        initial.set_seed(u64::MAX - 1);
        initial.add(b"resident", count);
        compare_stream(
            initial,
            &[
                (b"challenger", 100_000),
                (b"next", 100_000),
                (b"resident", 1),
                (b"after", 257),
            ],
        );
    }
}

#[test]
fn decay_cache_preserves_counter_wrap_and_zero_increment() {
    let mut initial = TopK::new(1, 1, 3, 0.9).unwrap();
    initial.set_seed(7);
    initial.add(b"resident", u32::MAX);
    compare_stream(
        initial,
        &[
            (b"resident", 1),
            (b"challenger", 0),
            (b"challenger", u32::MAX),
            (b"challenger", 2),
            (b"next", 17),
        ],
    );
}
