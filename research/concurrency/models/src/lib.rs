//! Finite models; not a production implementation.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use loom::sync::Arc;
    use loom::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
    use loom::thread;
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    use std::sync::Arc as HostArc;
    use std::sync::atomic::AtomicUsize as HostCounter;

    const LOCK: u64 = 1 << 63;
    const GENERATION: u64 = 1 << 32;
    const MAX_GENERATION: u64 = (1 << 31) - 1;

    #[derive(Clone, Copy, Debug)]
    enum Mode {
        Sc,
        Ar,
        Relaxed,
    }

    impl Mode {
        fn load(self) -> Ordering {
            match self {
                Self::Sc => Ordering::SeqCst,
                Self::Ar => Ordering::Acquire,
                Self::Relaxed => Ordering::Relaxed,
            }
        }
        fn cas(self) -> Ordering {
            match self {
                Self::Sc => Ordering::SeqCst,
                Self::Ar => Ordering::AcqRel,
                Self::Relaxed => Ordering::Relaxed,
            }
        }
        fn store(self) -> Ordering {
            match self {
                Self::Sc => Ordering::SeqCst,
                Self::Ar => Ordering::Release,
                Self::Relaxed => Ordering::Relaxed,
            }
        }
    }

    fn check(name: &'static str, f: impl Fn() + Sync + Send + 'static) {
        check_threads(name, 4, f);
    }

    fn check_threads(name: &'static str, max_threads: usize, f: impl Fn() + Sync + Send + 'static) {
        let mut builder = loom::model::Builder::new();
        builder.max_threads = max_threads;
        builder.max_branches = 256;
        builder.preemption_bound = Some(
            std::env::var("NAZO_MODEL_PREEMPTIONS")
                .map(|v| v.parse().unwrap())
                .unwrap_or(2),
        );
        builder.max_permutations = Some(
            std::env::var("NAZO_MODEL_PERMUTATIONS")
                .map(|v| v.parse().unwrap())
                .unwrap_or(50_000),
        );
        builder.checkpoint_interval = 1;
        let count = HostArc::new(HostCounter::new(0));
        let counter = count.clone();
        let result = catch_unwind(AssertUnwindSafe(|| {
            builder.check(move || {
                counter.fetch_add(1, Ordering::Relaxed);
                f();
            });
        }));
        eprintln!(
            "MODEL {name}: executions={} preemptions={:?} max_permutations={:?} max_branches={} result={}",
            count.load(Ordering::Relaxed),
            builder.preemption_bound,
            builder.max_permutations,
            builder.max_branches,
            if result.is_ok() {
                "no_counterexample"
            } else {
                "counterexample_or_error"
            },
        );
        if let Err(error) = result {
            resume_unwind(error);
        }
    }

    struct Cells<const N: usize> {
        cells: [AtomicU64; N],
        mode: Mode,
    }

    impl<const N: usize> Cells<N> {
        fn new(values: [u32; N], mode: Mode) -> Self {
            Self {
                cells: values.map(|v| AtomicU64::new(u64::from(v))),
                mode,
            }
        }

        // This function models one attempt. A production blocking/retrying API
        // would retry *before* invoking the once-only callback.
        fn reserve<const K: usize>(&self, ids: [usize; K]) -> Option<Reservation<'_, N, K>> {
            assert!(ids.windows(2).all(|w| w[0] < w[1]));
            let mut held = Reservation {
                store: self,
                ids,
                old: [0; K],
                acquired: 0,
                published: false,
            };
            for (i, id) in ids.into_iter().enumerate() {
                let old = self.cells[id].load(self.mode.load());
                if old & LOCK != 0
                    || self.cells[id]
                        .compare_exchange(old, old | LOCK, self.mode.cas(), self.mode.load())
                        .is_err()
                {
                    return None;
                }
                held.old[i] = old;
                held.acquired += 1;
            }
            Some(held)
        }

        fn scan<const K: usize>(&self, ids: [usize; K]) -> Option<[u32; K]> {
            let before = ids.map(|i| {
                // Explicit scheduling points also make transient lock states
                // visible to finite try-once readers in the model exploration.
                thread::yield_now();
                self.cells[i].load(self.mode.load())
            });
            if before.iter().any(|word| word & LOCK != 0) {
                return None;
            }
            let after = ids.map(|i| {
                thread::yield_now();
                self.cells[i].load(self.mode.load())
            });
            (before == after).then(|| before.map(|word| word as u32))
        }

        fn read(&self, id: usize) -> Option<u32> {
            let word = self.cells[id].load(self.mode.load());
            (word & LOCK == 0).then_some(word as u32)
        }
    }

    struct Reservation<'a, const N: usize, const K: usize> {
        store: &'a Cells<N>,
        ids: [usize; K],
        old: [u64; K],
        acquired: usize,
        published: bool,
    }

    impl<const N: usize, const K: usize> Reservation<'_, N, K> {
        fn values(&self) -> [u32; K] {
            self.old.map(|word| word as u32)
        }

        fn publish(mut self, values: [u32; K]) {
            // Check the complete footprint before publishing the first word.
            // Otherwise an exhaustion panic could leave a partial transaction.
            assert!(self.old.iter().all(|word| word >> 32 < MAX_GENERATION));
            for (i, value) in values.into_iter().enumerate() {
                let next = ((self.old[i] & !u64::from(u32::MAX)) + GENERATION) | u64::from(value);
                self.store.cells[self.ids[i]].store(next, self.store.mode.store());
            }
            self.published = true;
        }
    }

    impl<const N: usize, const K: usize> Drop for Reservation<'_, N, K> {
        fn drop(&mut self) {
            if !self.published {
                for i in 0..self.acquired {
                    self.store.cells[self.ids[i]].store(self.old[i], self.store.mode.store());
                }
            }
        }
    }

    struct SplitModel<const N: usize> {
        stamps: [AtomicU64; N],
        values: [AtomicU32; N],
    }

    impl<const N: usize> SplitModel<N> {
        fn new(values: [u32; N]) -> Self {
            Self {
                stamps: std::array::from_fn(|_| AtomicU64::new(0)),
                values: values.map(AtomicU32::new),
            }
        }

        fn reserve<const K: usize>(&self, ids: [usize; K]) -> Option<SplitHeld<'_, N, K>> {
            assert!(ids.windows(2).all(|w| w[0] < w[1]));
            let mut held = SplitHeld {
                owner: self,
                ids,
                stamps: [0; K],
                values: [0; K],
                count: 0,
            };
            for (i, id) in ids.into_iter().enumerate() {
                let stamp = self.stamps[id].load(Ordering::SeqCst);
                if stamp & LOCK != 0 || stamp == LOCK - 1 {
                    return None;
                }
                if self.stamps[id]
                    .compare_exchange(stamp, stamp | LOCK, Ordering::SeqCst, Ordering::SeqCst)
                    .is_err()
                {
                    return None;
                }
                held.stamps[i] = stamp;
                held.count += 1;
                held.values[i] = self.values[id].load(Ordering::SeqCst);
            }
            Some(held)
        }

        fn scan<const K: usize>(&self, ids: [usize; K]) -> Option<[u32; K]> {
            let first = ids.map(|id| {
                thread::yield_now();
                self.stamps[id].load(Ordering::SeqCst)
            });
            if first.iter().any(|stamp| stamp & LOCK != 0) {
                return None;
            }
            let values = ids.map(|id| {
                thread::yield_now();
                self.values[id].load(Ordering::SeqCst)
            });
            let second = ids.map(|id| {
                thread::yield_now();
                self.stamps[id].load(Ordering::SeqCst)
            });
            (first == second).then_some(values)
        }
    }

    struct SplitHeld<'a, const N: usize, const K: usize> {
        owner: &'a SplitModel<N>,
        ids: [usize; K],
        stamps: [u64; K],
        values: [u32; K],
        count: usize,
    }

    impl<const N: usize, const K: usize> SplitHeld<'_, N, K> {
        fn publish(mut self, values: [u32; K]) {
            // All arithmetic, staged changes and exhaustion checks precede data
            // stores. No modeled fallible operation remains during publication.
            let generations = self.stamps.map(|stamp| stamp + 1);
            for (id, value) in self.ids.into_iter().zip(values) {
                self.owner.values[id].store(value, Ordering::SeqCst);
            }
            for (id, generation) in self.ids.into_iter().zip(generations) {
                self.owner.stamps[id].store(generation, Ordering::SeqCst);
            }
            self.count = 0;
        }
    }

    impl<const N: usize, const K: usize> Drop for SplitHeld<'_, N, K> {
        fn drop(&mut self) {
            for i in 0..self.count {
                self.owner.stamps[self.ids[i]].store(self.stamps[i], Ordering::SeqCst);
            }
        }
    }

    #[test]
    fn split_overlapping_seqcst() {
        check("split_overlapping_seqcst", || {
            let cells = Arc::new(SplitModel::new([0, 0, 0]));
            let left = cells.clone();
            let right = cells.clone();
            let one = thread::spawn(move || {
                if let Some(held) = left.reserve([0, 1]) {
                    let [a, b] = held.values;
                    held.publish([a + 1, b + 1]);
                    true
                } else {
                    false
                }
            });
            let two = thread::spawn(move || {
                if let Some(held) = right.reserve([1, 2]) {
                    let [b, c] = held.values;
                    held.publish([b + 1, c + 1]);
                    true
                } else {
                    false
                }
            });
            if let Some([a, b, c]) = cells.scan([0, 1, 2]) {
                assert_eq!(b, a + c, "fractured split-payload transaction");
            }
            let a = u32::from(one.join().unwrap());
            let c = u32::from(two.join().unwrap());
            assert_eq!(cells.scan([0, 1, 2]), Some([a, a + c, c]));
        });
    }

    #[test]
    fn split_abort_before_payload_seqcst() {
        check("split_abort_before_payload_seqcst", || {
            let cells = Arc::new(SplitModel::new([7, 11]));
            let writer = cells.clone();
            let task = thread::spawn(move || {
                let held = writer.reserve([0, 1]).unwrap();
                let _staged = held.values.map(|value| value + 1);
                drop(held);
            });
            if let Some(values) = cells.scan([0, 1]) {
                assert_eq!(values, [7, 11]);
            }
            task.join().unwrap();
            assert_eq!(cells.scan([0, 1]), Some([7, 11]));
        });
    }

    fn equal_pair(mode: Mode) {
        let cells = Arc::new(Cells::new([0, 0], mode));
        let writer = cells.clone();
        let task = thread::spawn(move || {
            writer.reserve([0, 1]).unwrap().publish([1, 1]);
        });
        if let Some([a, b]) = cells.scan([0, 1]) {
            assert_eq!(a, b, "fractured equal-pair transaction");
        }
        task.join().unwrap();
        assert_eq!(cells.scan([0, 1]), Some([1, 1]));
    }

    #[test]
    fn equal_pair_seqcst() {
        check("equal_pair_seqcst", || equal_pair(Mode::Sc));
    }

    #[test]
    fn equal_pair_acquire_release() {
        check("equal_pair_acquire_release", || equal_pair(Mode::Ar));
    }

    #[test]
    fn reversed_pair_acquire_release() {
        check("reversed_pair_acquire_release", || {
            let cells = Arc::new(Cells::new([0, 0], Mode::Ar));
            let writer = cells.clone();
            let task = thread::spawn(move || {
                writer.reserve([0, 1]).unwrap().publish([1, 1]);
            });
            if let Some([b, a]) = cells.scan([1, 0]) {
                assert_eq!(a, b, "fractured reverse-order pair");
            }
            task.join().unwrap();
        });
    }

    fn iriw(mode: Mode) {
        let cells = Arc::new(Cells::new([0, 0], mode));
        let x = cells.clone();
        let y = cells.clone();
        let forward = cells.clone();
        let reverse = cells.clone();
        let wx = thread::spawn(move || x.reserve([0]).unwrap().publish([1]));
        let wy = thread::spawn(move || y.reserve([1]).unwrap().publish([1]));
        let rxy = thread::spawn(move || forward.scan([0, 1]));
        let ryx = thread::spawn(move || reverse.scan([1, 0]));
        let a = rxy.join().unwrap();
        let b = ryx.join().unwrap();
        assert!(
            !(a == Some([1, 0]) && b == Some([1, 0])),
            "IRIW snapshots have no common linearization order"
        );
        wx.join().unwrap();
        wy.join().unwrap();
    }

    #[test]
    fn iriw_seqcst() {
        check_threads("iriw_seqcst", 5, || iriw(Mode::Sc));
    }

    #[test]
    #[ignore = "bounded Loom search missed the axiomatic IRIW counterexample; not an acceptance gate"]
    fn exploratory_iriw_acquire_release() {
        check_threads("exploratory_iriw_acquire_release", 5, || iriw(Mode::Ar));
    }

    #[test]
    fn negative_iriw_axiomatic_witness() {
        // A specific RA-fragment execution, not a general C++ model checker.
        // An entry records location, optional write-rank in that location's MO,
        // and optional reads-from event. RMW events both read and write.
        // Events 0/1 initialize x/y; 2..4 write x; 5..7 write y;
        // 8..11 are Rxy's double collect; 12..15 are Ryx's double collect.
        let events: [(usize, Option<usize>, Option<usize>); 16] = [
            (0, Some(0), None),
            (1, Some(0), None),
            (0, None, Some(0)),
            (0, Some(1), Some(0)),
            (0, Some(2), None),
            (1, None, Some(1)),
            (1, Some(1), Some(1)),
            (1, Some(2), None),
            (0, None, Some(4)),
            (1, None, Some(1)),
            (0, None, Some(4)),
            (1, None, Some(1)),
            (1, None, Some(7)),
            (0, None, Some(0)),
            (1, None, Some(7)),
            (0, None, Some(0)),
        ];
        let mut hb = [[false; 16]; 16];
        // Initialization happens-before every worker action.
        for row in &mut hb[..2] {
            row[2..].fill(true);
        }
        // Sequenced-before within each writer and each reader.
        for thread in [
            &[2, 3, 4][..],
            &[5, 6, 7],
            &[8, 9, 10, 11],
            &[12, 13, 14, 15],
        ] {
            for pair in thread.windows(2) {
                hb[pair[0]][pair[1]] = true;
            }
        }
        // Release/Acquire synchronizes-with edges for noninitial reads.
        for (reader, &(_, _, source)) in events.iter().enumerate() {
            if let Some(source) = source.filter(|&source| source >= 2) {
                hb[source][reader] = true;
            }
        }
        for via in 0..16 {
            for from in 0..16 {
                for to in 0..16 {
                    hb[from][to] |= hb[from][via] && hb[via][to];
                }
            }
        }
        assert!((0..16).all(|i| !hb[i][i]), "HB must be acyclic");
        for (i, &(loc_i, write_i, rf_i)) in events.iter().enumerate() {
            if let Some(source) = rf_i {
                assert_eq!(events[source].0, loc_i);
                assert!(events[source].1.is_some());
                assert!(!hb[i][source], "a read cannot happen-before its source");
                if let Some(rank) = write_i {
                    assert_eq!(events[source].1.unwrap() + 1, rank, "RMW atomicity");
                }
            }
            for (j, &(loc_j, write_j, rf_j)) in events.iter().enumerate() {
                if loc_i != loc_j || !hb[i][j] {
                    continue;
                }
                if let (Some(a), Some(b)) = (write_i, write_j) {
                    assert!(a < b, "write-write coherence");
                }
                if let (Some(a), Some(source)) = (write_i, rf_j) {
                    assert!(a <= events[source].1.unwrap(), "write-read coherence");
                }
                if let (Some(a), Some(b)) = (rf_i, rf_j) {
                    assert!(
                        events[a].1.unwrap() <= events[b].1.unwrap(),
                        "read-read coherence"
                    );
                }
                if let (Some(source), Some(b)) = (rf_i, write_j) {
                    assert!(events[source].1.unwrap() < b, "read-write coherence");
                }
            }
        }
        // Every word is unlocked when read. Both readers accept their two
        // identical collections: Rxy=(x1,y0); Ryx=(y1,x0).
        let word = |event: usize| match events[event].1.unwrap() {
            0 => 0,
            1 => LOCK,
            2 => GENERATION | 1,
            _ => unreachable!(),
        };
        let reads = |ids: [usize; 2]| ids.map(|id| word(events[id].2.unwrap()));
        assert_eq!(reads([8, 9]), reads([10, 11]));
        assert_eq!(reads([12, 13]), reads([14, 15]));
        assert_eq!(reads([8, 9]).map(|v| v as u32), [1, 0]);
        assert_eq!(reads([12, 13]).map(|v| v as u32), [1, 0]);
        // Required global order is Wx < Rxy < Wy < Ryx < Wx.
        let cycle = [0, 1, 2, 3, 0];
        let mut reach = [[false; 4]; 4];
        for edge in cycle.windows(2) {
            reach[edge[0]][edge[1]] = true;
        }
        for via in 0..4 {
            for from in 0..4 {
                for to in 0..4 {
                    reach[from][to] |= reach[from][via] && reach[via][to];
                }
            }
        }
        assert!(
            (0..4).all(|i| reach[i][i]),
            "no acyclic linearization exists"
        );
    }

    #[test]
    #[ignore = "exploratory falsification attempt; a pass does not justify Relaxed ordering"]
    fn exploratory_relaxed_packed_collect() {
        check("exploratory_relaxed_packed_collect", || {
            equal_pair(Mode::Relaxed)
        });
    }

    fn overlapping_writers(mode: Mode) {
        let cells = Arc::new(Cells::new([0, 0, 0], mode));
        let left = cells.clone();
        let right = cells.clone();
        let one = thread::spawn(move || {
            if let Some(held) = left.reserve([0, 1]) {
                let [a, b] = held.values();
                held.publish([a + 1, b + 1]);
                true
            } else {
                false
            }
        });
        let two = thread::spawn(move || {
            if let Some(held) = right.reserve([1, 2]) {
                let [b, c] = held.values();
                held.publish([b + 1, c + 1]);
                true
            } else {
                false
            }
        });
        if let Some([a, b, c]) = cells.scan([0, 1, 2]) {
            assert_eq!(b, a + c, "fractured overlapping transaction");
        }
        let a = u32::from(one.join().unwrap());
        let c = u32::from(two.join().unwrap());
        assert_eq!(cells.scan([0, 1, 2]), Some([a, a + c, c]));
    }

    #[test]
    fn overlapping_seqcst() {
        check("overlapping_seqcst", || overlapping_writers(Mode::Sc));
    }

    #[test]
    fn overlapping_acquire_release() {
        check("overlapping_acquire_release", || {
            overlapping_writers(Mode::Ar)
        });
    }

    #[test]
    fn disjoint_acquire_release() {
        check("disjoint_acquire_release", || {
            let cells = Arc::new(Cells::new([0, 0, 0, 0], Mode::Ar));
            let left = cells.clone();
            let right = cells.clone();
            let one = thread::spawn(move || left.reserve([0, 1]).unwrap().publish([1, 1]));
            let two = thread::spawn(move || right.reserve([2, 3]).unwrap().publish([2, 2]));
            if let Some([a, b, c, d]) = cells.scan([0, 1, 2, 3]) {
                assert_eq!(a, b, "fractured left transaction");
                assert_eq!(c, d, "fractured right transaction");
            }
            one.join().unwrap();
            two.join().unwrap();
            assert_eq!(cells.scan([0, 1, 2, 3]), Some([1, 1, 2, 2]));
        });
    }

    #[test]
    fn abort_restores_unpublished_words() {
        check("abort_restores_unpublished_words", || {
            let cells = Arc::new(Cells::new([7, 7], Mode::Ar));
            let writer = cells.clone();
            let task = thread::spawn(move || {
                let held = writer.reserve([0, 1]).unwrap();
                let _staged = held.values().map(|x| x + 1);
                // The same guard Drop runs on a callback unwind.
                drop(held);
            });
            if let Some(values) = cells.scan([0, 1]) {
                assert_eq!(values, [7, 7]);
            }
            task.join().unwrap();
            assert_eq!(cells.scan([0, 1]), Some([7, 7]));
        });
    }

    #[test]
    fn durable_event_precedes_observable_publication() {
        check("durable_event_precedes_observable_publication", || {
            let cells = Arc::new(Cells::new([0, 0], Mode::Ar));
            let synced = Arc::new(AtomicBool::new(false));
            let writer = cells.clone();
            let sync_writer = synced.clone();
            let task = thread::spawn(move || {
                let held = writer.reserve([0, 1]).unwrap();
                sync_writer.store(true, Ordering::Relaxed);
                held.publish([1, 1]);
            });
            if let Some([a, b]) = cells.scan([0, 1]) {
                assert_eq!(a, b);
                if a == 1 {
                    assert!(synced.load(Ordering::Relaxed));
                }
            }
            if cells.read(0) == Some(1) {
                assert!(synced.load(Ordering::Relaxed));
            }
            task.join().unwrap();
        });
    }

    #[test]
    #[should_panic(expected = "fractured independently published pair")]
    fn negative_independent_publication() {
        check("negative_independent_publication", || {
            let cells = Arc::new([AtomicU64::new(0), AtomicU64::new(0)]);
            let writer = cells.clone();
            let task = thread::spawn(move || {
                writer[0].store(GENERATION | 1, Ordering::SeqCst);
                writer[1].store(GENERATION | 1, Ordering::SeqCst);
            });
            let first = cells.each_ref().map(|c| c.load(Ordering::SeqCst));
            let second = cells.each_ref().map(|c| c.load(Ordering::SeqCst));
            if first == second {
                assert_eq!(
                    first[0] as u32, first[1] as u32,
                    "fractured independently published pair"
                );
            }
            task.join().unwrap();
        });
    }

    #[test]
    #[should_panic(expected = "published before modeled sync completion")]
    fn negative_publication_before_durable() {
        check("negative_publication_before_durable", || {
            let value = Arc::new(AtomicU64::new(0));
            let synced = Arc::new(AtomicBool::new(false));
            let writer = value.clone();
            let sync_writer = synced.clone();
            let task = thread::spawn(move || {
                writer.store(1, Ordering::Release);
                sync_writer.store(true, Ordering::Release);
            });
            if value.load(Ordering::Acquire) == 1 {
                assert!(
                    synced.load(Ordering::Acquire),
                    "published before modeled sync completion"
                );
            }
            task.join().unwrap();
        });
    }

    #[test]
    #[should_panic(expected = "relaxed publication did not publish payload")]
    fn negative_relaxed_payload_publication() {
        check("negative_relaxed_payload_publication", || {
            let value = Arc::new(AtomicU64::new(0));
            let published = Arc::new(AtomicBool::new(false));
            let writer = value.clone();
            let flag = published.clone();
            let task = thread::spawn(move || {
                writer.store(1, Ordering::Relaxed);
                flag.store(true, Ordering::Relaxed);
            });
            if published.load(Ordering::Relaxed) {
                assert_eq!(
                    value.load(Ordering::Relaxed),
                    1,
                    "relaxed publication did not publish payload"
                );
            }
            task.join().unwrap();
        });
    }

    #[test]
    #[should_panic(expected = "reader retained reclaimed identity")]
    fn negative_load_then_reclaim() {
        check("negative_load_then_reclaim", || {
            let root = Arc::new(AtomicUsize::new(0));
            let reclaimed = Arc::new(AtomicBool::new(false));
            let writer = root.clone();
            let retirement = reclaimed.clone();
            let task = thread::spawn(move || {
                writer.store(1, Ordering::Release);
                retirement.store(true, Ordering::Release);
            });
            let observed = root.load(Ordering::Acquire);
            if observed == 0 {
                assert!(
                    !reclaimed.load(Ordering::Acquire),
                    "reader retained reclaimed identity"
                );
            }
            task.join().unwrap();
        });
    }

    #[test]
    fn negative_unversioned_aba_trace() {
        // A concrete SC schedule suffices to refute the unversioned design.
        // Each publication below represents a *complete* locked pair update,
        // and all reader loads occur between transactions, never in a lock.
        let mut pair = [0u32, 0];
        let a0 = pair[0];
        pair = [1, 1];
        let b0 = pair[1];
        pair = [0, 0];
        let a1 = pair[0];
        pair = [1, 1];
        let b1 = pair[1];
        assert_eq!([a0, b0], [a1, b1], "broken collect would accept");
        assert_ne!(a0, b0, "accepted values never form a committed snapshot");
    }

    #[test]
    fn negative_prepared_old_version_serialization_cycle() {
        // Follow-up after freezing the independent first-round model design.
        // T1 validates its read of y=0, but does not reserve that dependency.
        let mut committed = [0u32, 0];
        let t1_read_y = committed[1];
        let t1_prepared_x = t1_read_y + 1;
        assert_eq!(committed[1], t1_read_y); // T1's premature validation
        committed[1] = 1; // T2 commits y=1 and returns.
        let t3_snapshot = committed; // T3 reads x=0, y=1 and returns.
        committed[0] = t1_prepared_x; // T1 finally publishes x=1.
        assert_eq!(t3_snapshot, [0, 1]);
        assert_eq!(committed, [1, 1]);
        // T1's y=0 imposes T1<T2. T3's y=1 imposes T2<T3.
        // T3's x=0 imposes T3<T1. No serial order satisfies all three.
        let dependencies = [(0, 1), (1, 2), (2, 0)];
        let orders = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        assert!(
            orders
                .into_iter()
                .all(|order| dependencies.iter().any(|(a, b)| {
                    order.iter().position(|x| x == a).unwrap()
                        > order.iter().position(|x| x == b).unwrap()
                }))
        );
    }
}
