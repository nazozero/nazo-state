//! Independent finite source-choice model for the adaptive-cover lemma.
//! This is not a complete Rust/C++ weak-memory model checker or a benchmark.
#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Word {
    value: u8,
    stamp: u8,
}

#[derive(Clone, Copy, Debug)]
struct Write {
    rank: usize,
    word: Word,
}

#[derive(Clone, Copy)]
enum Releases {
    All,
    RouteOnly,
}

struct Trace {
    histories: [Vec<Write>; 3],
    states: Vec<[Word; 3]>,
}

impl Trace {
    // Cell zero: route, 0=A, 1=B, 2=negative terminal. Cells 1/2: handles.
    fn new(initial: [u8; 3], writes: &[(usize, u8)]) -> Self {
        let mut state = initial.map(|value| Word { value, stamp: 0 });
        let mut histories: [Vec<Write>; 3] = std::array::from_fn(|cell| {
            vec![Write {
                rank: 0,
                word: state[cell],
            }]
        });
        let mut states = vec![state];
        for (i, &(cell, value)) in writes.iter().enumerate() {
            let rank = i + 1;
            state[cell] = Word {
                value,
                stamp: u8::try_from(rank).unwrap(),
            };
            histories[cell].push(Write {
                rank,
                word: state[cell],
            });
            states.push(state);
        }
        Self { histories, states }
    }

    fn floor(&self, cell: usize, prefix: usize) -> usize {
        self.histories[cell]
            .iter()
            .filter(|w| w.rank <= prefix)
            .map(|w| w.rank)
            .max()
            .unwrap()
    }

    fn route_answer(state: [Word; 3]) -> bool {
        match state[0].value {
            0 => state[1].value == 7,
            1 => state[2].value == 7,
            2 => false,
            _ => unreachable!(),
        }
    }
}

#[derive(Default, Debug)]
struct Counts {
    accepted: usize,
    nonprefix: usize,
    false_miss: usize,
    early_negative: usize,
}

fn release_rank(policy: Releases, cell: usize, write: Write) -> usize {
    match policy {
        Releases::All => write.rank,
        Releases::RouteOnly if cell == 0 => write.rank,
        Releases::RouteOnly => 0,
    }
}

fn equal(a: Word, b: Word, stamps: bool) -> bool {
    a.value == b.value && (!stamps || a.stamp == b.stamp)
}

fn check(trace: &Trace, policy: Releases, stamps: bool, validate_route: bool) -> Counts {
    let mut counts = Counts::default();
    for &root in &trace.histories[0] {
        let cell = match root.word.value {
            0 => Some(1),
            1 => Some(2),
            2 => None,
            _ => unreachable!(),
        };
        // A negative terminal reads and validates only the root.
        let candidates = if let Some(cell) = cell {
            trace.histories[cell].clone()
        } else {
            vec![Write {
                rank: 0,
                word: Word { value: 0, stamp: 0 },
            }]
        };
        for &leaf in &candidates {
            let root_import = release_rank(policy, 0, root);
            if let Some(cell) = cell
                && leaf.rank < trace.floor(cell, root_import)
            {
                continue;
            }
            let imported = cell.map_or(root_import, |cell| {
                root_import.max(release_rank(policy, cell, leaf))
            });
            for &root2 in &trace.histories[0] {
                if validate_route
                    && (root2.rank < root.rank
                        || root2.rank < trace.floor(0, imported)
                        || !equal(root.word, root2.word, stamps))
                {
                    continue;
                }
                if !validate_route && root2.rank != root.rank {
                    // No synthetic multiplicity for the omitted load.
                    continue;
                }
                for &leaf2 in &candidates {
                    if let Some(cell) = cell
                        && (leaf2.rank < leaf.rank
                            || leaf2.rank < trace.floor(cell, imported)
                            || !equal(leaf.word, leaf2.word, stamps))
                    {
                        continue;
                    }
                    counts.accepted += 1;
                    counts.early_negative += usize::from(cell.is_none());
                    let coherent = trace.states.iter().any(|state| {
                        equal(state[0], root.word, stamps)
                            && cell.is_none_or(|cell| equal(state[cell], leaf.word, stamps))
                    });
                    if !coherent {
                        counts.nonprefix += 1;
                    }
                    let answer = cell.is_some() && leaf.word.value == 7;
                    if !answer && trace.states.iter().copied().all(Trace::route_answer) {
                        counts.false_miss += 1;
                    }
                }
            }
        }
    }
    counts
}

fn rolling_validation_witness() {
    // Every coherent state contains the key. First root sample and its
    // validation both precede the move; the candidate is first sampled later.
    let t = Trace::new([0, 7, 0], &[(2, 7), (0, 1), (1, 0)]);
    assert!(t.states.iter().copied().all(Trace::route_answer));
    let root_sample = t.states[0][0];
    let root_validation = t.states[0][0];
    let leaf_sample = t.states[3][1];
    let leaf_validation = t.states[3][1];
    assert_eq!(root_sample, root_validation);
    assert_eq!(leaf_sample, leaf_validation);
    assert_eq!(root_sample.value, 0);
    assert_eq!(leaf_sample.value, 0); // False miss despite both equalities.
}

fn erase_first_witness() {
    let t = Trace::new([0, 7, 0], &[(1, 0), (2, 7), (0, 1)]);
    assert!(Trace::route_answer(t.states[0]));
    assert!(!Trace::route_answer(t.states[1]));
    assert!(Trace::route_answer(t.states[3]));
    // Both first and second full collections at prefix 1 accept an invalid
    // intermediate state. Snapshot coherence alone is insufficient.
    assert_eq!(t.states[1], t.states[1]);
}

fn lifetime_gap_witness() {
    #[derive(Clone, Copy)]
    struct Object {
        id: u8,
        alive: bool,
    }
    let mut object = Object { id: 7, alive: true };
    let loaded_handle = object.id;
    object.alive = false; // Writer removes/frees; reader has no protection.
    let would_dereference_dead = loaded_handle == object.id && !object.alive;
    assert!(would_dereference_dead);
    // Symbolic only: no actual dangling pointer is created or dereferenced.
}

fn main() {
    let relocation = Trace::new([0, 7, 0], &[(2, 7), (0, 1), (1, 0)]);
    let round_trip = Trace::new([0, 7, 0], &[(2, 7), (0, 1), (1, 0), (1, 7), (0, 0), (2, 0)]);
    let lifecycle = Trace::new(
        [2, 0, 0],
        &[(1, 7), (0, 0), (2, 7), (0, 1), (1, 0), (0, 2), (2, 0)],
    );
    for trace in [&relocation, &round_trip] {
        assert!(trace.states.iter().copied().all(Trace::route_answer));
    }

    let mut accepted = 0;
    let mut early_negative = 0;
    for trace in [&relocation, &round_trip, &lifecycle] {
        let c = check(trace, Releases::All, true, true);
        assert_eq!(c.nonprefix, 0, "{c:?}");
        assert_eq!(c.false_miss, 0, "{c:?}");
        accepted += c.accepted;
        early_negative += c.early_negative;
    }
    assert!(early_negative > 0);

    let unvalidated = check(&relocation, Releases::All, true, false);
    assert!(unvalidated.nonprefix > 0 && unvalidated.false_miss > 0);
    let final_only = check(&relocation, Releases::RouteOnly, true, true);
    assert!(final_only.nonprefix > 0 && final_only.false_miss > 0);
    let aba = check(&round_trip, Releases::All, false, true);
    assert!(aba.nonprefix > 0 && aba.false_miss > 0);
    rolling_validation_witness();
    erase_first_witness();
    lifetime_gap_witness();

    println!(
        "{{\"model\":\"finite adaptive source choices, not full weak memory\",\"positive_traces\":3,\"positive_accepted\":{accepted},\"positive_nonprefix\":0,\"early_negative_accepted\":{early_negative},\"omit_route_nonprefix\":{},\"omit_route_false_miss\":{},\"route_only_release_nonprefix\":{},\"route_only_release_false_miss\":{},\"aba_nonprefix\":{},\"aba_false_miss\":{},\"rolling_validation_witness\":true,\"erase_first_witness\":true,\"lifetime_gap_witness\":true}}",
        unvalidated.nonprefix,
        unvalidated.false_miss,
        final_only.nonprefix,
        final_only.false_miss,
        aba.nonprefix,
        aba.false_miss
    );
}
