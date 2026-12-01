// The only shard field used by the real revise_expiry is the atomic gate.
// The shared lock itself is outside this sequential small-state probe.
use std::collections::{HashSet, VecDeque};
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

struct Shard<K, V>(PhantomData<(K, V)>, AtomicU64);
include!(env!("DEBT_METHODS"));

type Key = u8;
const ABSENT: Key = 0;
const IMMORTAL: Key = 1;
const KEYS: usize = 3;
const LAST: Key = 8;

struct Times {
    origin: Instant,
    // An index doubles as the raw deadline's representation in the resident oracle.
    raw: [Instant; LAST as usize + 1],
}
impl Times {
    fn new() -> Self {
        let origin = Instant::now();
        let before = origin - Duration::from_nanos(2);
        let last_finite = origin + Duration::from_nanos(u64::MAX - 1);
        Self { origin, raw: [
            before, before, before, before + Duration::from_nanos(1), origin,
            origin + Duration::from_nanos(1), origin + Duration::from_nanos(2),
            last_finite, last_finite + Duration::from_nanos(1),
        ] }
    }
    fn absolute(&self, id: Key) -> Option<Instant> {
        (id > IMMORTAL).then_some(self.raw[id as usize])
    }
    // Independent mathematical definition of saturation, using the selected dates.
    fn expected_tick(&self, id: Key) -> u64 {
        match id {
            0 | 1 => u64::MAX,
            2..=4 => 0,
            5 => 1,
            6 => 2,
            7 | 8 => u64::MAX - 1,
            _ => unreachable!(),
        }
    }
}

#[derive(Hash, Eq, PartialEq, Clone, Copy, Debug)]
struct State {
    resident: [Key; KEYS],
    gate: u64,
    count: usize,
    other: u64,
}
impl State {
    const EMPTY: Self = Self {
        resident: [ABSENT; KEYS], gate: u64::MAX, count: 0, other: u64::MAX,
    };
    fn debt(self) -> DeadlineDebt {
        DeadlineDebt { at_gate: self.count, other: self.other }
    }
    fn replace(mut self, i: usize, new: Key, amend: bool, times: &Times) -> Self {
        let old = if amend { times.absolute(self.resident[i]) } else { None };
        let shard = Shard::<(), ()>(PhantomData, AtomicU64::new(self.gate));
        let mut debt = self.debt();
        if new != ABSENT {
            shard.revise_expiry(&mut debt, times.origin, old, times.absolute(new));
        }
        // Delete, including transactional delete, retains summary debt. Replacement
        // and transactional put declare only the new deadline at their call sites.
        self.resident[i] = new;
        self.resident.sort_unstable();
        Self { gate: shard.1.load(Ordering::Relaxed), count: debt.at_gate, other: debt.other, ..self }
    }
    fn check(self, times: &Times) {
        let ticks = self.resident.map(|id| times.expected_tick(id));
        let real = ticks.into_iter().min().unwrap();
        assert!(self.gate <= real, "missed deadline {self:?}, min {real}");
        if self.gate == u64::MAX {
            assert_eq!((self.count, self.other), (0, u64::MAX));
            return;
        }
        assert!(self.count > 0 && self.other > self.gate);
        if self.count != usize::MAX {
            let witnesses = ticks.iter().filter(|&&n| n == self.gate).count();
            assert!(self.count >= witnesses, "{self:?}");
            let later = ticks.into_iter().filter(|&n| n > self.gate).min().unwrap_or(u64::MAX);
            assert!(self.other <= later, "{self:?}");
        }
    }
    fn sweep(self, now_id: Key, reverse: bool, times: &Times) -> Self {
        let now = times.raw[now_id as usize];
        let mut expected = self.resident;
        for k in &mut expected {
            if times.absolute(*k).is_some_and(|d| d <= now) { *k = ABSENT; }
        }
        expected.sort_unstable();
        if self.gate > times.expected_tick(now_id) {
            assert_eq!(self.resident, expected, "skipped a real victim {self:?}");
            return self;
        }
        // Only the full oracle decides what survives. Rebuild exactly the same
        // debt.add contributions as extract_if would for those survivors.
        let mut next = Self { resident: expected, ..Self::EMPTY };
        let mut debt = DeadlineDebt::EMPTY;
        let mut order = expected;
        if reverse { order.reverse(); }
        for key in order {
            if let Some(deadline) = times.absolute(key) {
                debt.add(&mut next.gate, expiry_tick(times.origin, deadline));
            }
        }
        next.count = debt.at_gate;
        next.other = debt.other;
        assert_eq!(next.gate, expected.into_iter().map(|k| times.expected_tick(k)).min().unwrap());
        next
    }
}

fn enumerate(times: &Times, depth_limit: Option<u16>, lower_saturation: Option<usize>) {
    let mut queue = VecDeque::from([(State::EMPTY, 0_u16)]);
    let mut seen = HashSet::from([State::EMPTY]);
    let mut checked = 0_u64;
    let mut max_depth = 0;
    let mut unknown = 0;
    while let Some((state, depth)) = queue.pop_front() {
        state.check(times);
        max_depth = max_depth.max(depth);
        unknown += u64::from(state.count == usize::MAX);
        if depth_limit == Some(depth) { continue; }
        let mut enqueue = |mut next: State| {
            // This separate run forces unknown at a much smaller multiplicity.
            // The exact-prefix run never transforms a count.
            if lower_saturation.is_some_and(|n| next.count >= n) { next.count = usize::MAX; }
            next.check(times);
            checked += 1;
            if seen.insert(next) { queue.push_back((next, depth + 1)); }
        };
        for i in 0..KEYS {
            if i > 0 && state.resident[i] == state.resident[i - 1] { continue; }
            for new in ABSENT..=LAST {
                enqueue(state.replace(i, new, false, times));
                // Permit any resident renewal even if a preceding modeled sweep
                // used a later clock. This overapproximates legal serialized edits.
                if state.resident[i] != ABSENT && new != ABSENT {
                    enqueue(state.replace(i, new, true, times));
                }
            }
        }
        for now in 2..=LAST {
            for reverse in [false, true] { enqueue(state.sweep(now, reverse, times)); }
        }
    }
    println!("depth_limit={depth_limit:?} forced_saturation={lower_saturation:?} states={} transitions={} max_depth={} unknown_states={}", seen.len(), checked, max_depth, unknown);
}

fn main() {
    let times = Times::new();
    for id in 2..=LAST {
        assert_eq!(expiry_tick(times.origin, times.raw[id as usize]), times.expected_tick(id));
    }
    // Synthesize legitimate accumulated surplus just below integer saturation.
    let near = State { resident: [0, 5, 6], gate: 1, count: usize::MAX - 1, other: 2 };
    let saturated = near.replace(1, 5, false, &times);
    assert_eq!(saturated.count, usize::MAX);
    let cancelled = saturated.replace(1, IMMORTAL, true, &times);
    assert_eq!((cancelled.gate, cancelled.count), (1, usize::MAX));
    let repaired = cancelled.sweep(5, false, &times);
    assert_eq!((repaired.gate, repaired.count), (2, 1));
    enumerate(&times, Some(8), None);
    enumerate(&times, None, Some(4));
    println!("PASS: independent exact resident deadline/census and full-sweep oracle");
}
