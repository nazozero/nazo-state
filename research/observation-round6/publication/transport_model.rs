//! Finite semantic verification, not a timing benchmark or weak-memory model.
#![forbid(unsafe_code)]

const INF: u8 = 5;

fn digits(mut x: usize, base: usize, n: usize) -> Vec<usize> {
    (0..n)
        .map(|_| {
            let r = x % base;
            x /= base;
            r
        })
        .collect()
}

fn phi(anchor: i32, deadline: Option<i32>) -> u8 {
    deadline.map_or(INF, |d| (d - anchor).clamp(0, i32::from(INF - 1)) as u8)
}

fn convert(source: i32, target: i32, lower: u8) -> u8 {
    match lower {
        0 => 0,
        INF => INF,
        l => phi(target, Some(source + i32::from(l))),
    }
}

fn main() {
    let mut transformations = 0_u64;
    let mut group_checks = 0_u64;
    for n in 0..=3 {
        for raw_deadlines in 0..3_usize.pow(n as u32) {
            let deadlines = digits(raw_deadlines, 3, n)
                .into_iter()
                .map(|x| x as u8 + 1)
                .collect::<Vec<_>>();
            for raw_sources in 0..3_usize.pow(n as u32) {
                let sources = digits(raw_sources, 3, n);
                let mut exact_old = [INF; 3];
                for i in 0..n {
                    exact_old[sources[i]] = exact_old[sources[i]].min(deadlines[i]);
                }
                for a in 0..=exact_old[0] {
                    for b in 0..=exact_old[1] {
                        for c in 0..=exact_old[2] {
                            let gates = [a, b, c];
                            for raw_targets in 0..4_usize.pow(n as u32) {
                                // Target 3 means deletion. Every other identity is moved once.
                                let targets = digits(raw_targets, 4, n);
                                let mut transported = [INF; 3];
                                let mut exact_new = [INF; 3];
                                for i in 0..n {
                                    let t = targets[i];
                                    if t < 3 {
                                        transported[t] = transported[t].min(gates[sources[i]]);
                                        exact_new[t] = exact_new[t].min(deadlines[i]);
                                    }
                                }
                                // No fresh arrival, or one fresh identity with an exact deadline.
                                for incoming in 0..10 {
                                    let mut bound = transported;
                                    let mut actual = exact_new;
                                    if incoming != 0 {
                                        let target = (incoming - 1) / 3;
                                        let deadline = ((incoming - 1) % 3 + 1) as u8;
                                        bound[target] = bound[target].min(deadline);
                                        actual[target] = actual[target].min(deadline);
                                    }
                                    for t in 0..3 {
                                        assert!(bound[t] <= actual[t]);
                                        for now in 0..INF {
                                            if now < bound[t] {
                                                assert!(now < actual[t]);
                                            }
                                        }
                                        group_checks += 1;
                                    }
                                    transformations += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut conversions = 0_u64;
    for source in -4..=4 {
        for target in -4..=4 {
            for deadline in (-8..=12).map(Some).chain([None]) {
                let encoded = phi(source, deadline);
                for lower in 0..=encoded {
                    assert!(convert(source, target, lower) <= phi(target, deadline));
                    conversions += 1;
                }
            }
        }
    }

    // A source summary may spread even when its minimum record does not move.
    // A={x:1,y:4}, B={z:4}; move y to B, retaining x in A.
    let source_gate = 1;
    let destination_gate = 4;
    let propagated = destination_gate.min(source_gate);
    assert_eq!(propagated, 1);
    assert!(2 >= propagated && 2 < 4); // false scan at B, while no B record is due

    // Splitting after removing the old minimum clones stale evidence.
    let split_children = 4_usize;
    let stale_parent = 1;
    let exact_child_minima = [4; 4];
    let false_scans = exact_child_minima
        .iter()
        .filter(|&&minimum| 2 >= stale_parent && 2 < minimum)
        .count();
    assert_eq!(false_scans, split_children);

    // Omitting one real source->destination relation can create a false skip.
    let inherited_from_unseen_source = 1;
    let retained_wrong_gate = 4;
    assert!(2 < retained_wrong_gate && inherited_from_unseen_source <= 2);

    // Different anchors: copying a source's numeric gate is unsound.
    let d = Some(3);
    assert_eq!(phi(0, d), 3);
    assert_eq!(phi(2, d), 1);
    assert!(phi(2, Some(4)) < phi(0, d));
    assert_eq!(convert(0, 2, 3), 1);

    // Source zero does not mean the deadline is at/after the source anchor.
    assert_eq!(phi(3, Some(0)), 0);
    assert!(phi(0, Some(3)) > phi(0, Some(0)));
    assert_eq!(convert(3, 0, 0), 0);

    println!(
        "{{\"schema\":1,\"record_bound\":3,\"groups\":3,\"transport_cases\":{transformations},\"group_checks\":{group_checks},\"anchor_conversion_cases\":{conversions},\"explicit_counterexamples\":5,\"violations\":0,\"scope\":\"finite sequential semantics; no pointers, weak memory, native lifetime or performance claim\"}}"
    );
}
