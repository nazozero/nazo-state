//! A single ordered snapshot export over stable, reusable physical slot numbers.
//! No native I/O, background workers, or global allocator changes.
use std::collections::HashMap;
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

const BLOCK: usize = 64;
const CUT_TIME: u64 = 100;
type Slot = Option<Arc<Row>>;
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    key: Arc<[u8]>,
    data: Vec<u8>,
    expiry: u64,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Policy {
    Eager,
    Row,
    Blocks,
    Hybrid,
    Owned,
}
impl Policy {
    fn parse(s: &str) -> Self {
        match s {
            "eager" => Self::Eager,
            "row" => Self::Row,
            "blocks" => Self::Blocks,
            "hybrid" => Self::Hybrid,
            "owned" => Self::Owned,
            _ => panic!("policy"),
        }
    }
}
#[derive(Clone)]
struct Cell {
    id: usize,
    data: [u8; BLOCK],
}
struct Delta {
    expiry: u64,
    cells: Vec<Cell>,
}
impl Delta {
    fn bounds(&self, lo: usize, hi: usize) -> (usize, usize) {
        let first = self.cells.partition_point(|cell| cell.id < lo);
        let past = self.cells.partition_point(|cell| cell.id <= hi);
        (first, past)
    }
    fn capture(&mut self, data: &[u8], lo: usize, hi: usize, mut pos: usize, copied: &mut u64) {
        for id in lo..=hi {
            if self.cells.get(pos).is_none_or(|c| c.id != id) {
                let start = id * BLOCK;
                let block = &data[start..data.len().min(start + BLOCK)];
                let mut original = [0; BLOCK];
                original[..block.len()].copy_from_slice(block);
                self.cells.insert(pos, Cell { id, data: original });
                *copied += block.len() as u64;
            }
            pos += 1;
        }
    }
    fn restore(self, row: &mut Row, copied: &mut u64) {
        row.expiry = self.expiry;
        for cell in self.cells {
            let start = cell.id * BLOCK;
            let n = (row.data.len() - start).min(BLOCK);
            row.data[start..start + n].copy_from_slice(&cell.data[..n]);
            *copied += n as u64;
        }
    }
}
enum Old {
    Whole(Slot),
    Delta(Delta),
}
struct Cut {
    policy: Policy,
    frontier: usize,
    end: usize,
    time: u64,
    roots: Vec<Slot>,
    before: HashMap<usize, Old>,
    copied: u64,
}
impl Cut {
    fn new(policy: Policy, slots: &[Slot], time: u64) -> Self {
        Self {
            policy,
            frontier: 0,
            end: slots.len(),
            time,
            roots: if policy == Policy::Eager {
                slots.to_vec()
            } else {
                Vec::new()
            },
            before: HashMap::new(),
            copied: 0,
        }
    }
    fn pending(&self, i: usize) -> bool {
        self.frontier <= i && i < self.end
    }
    fn replace(&mut self, slots: &mut Vec<Slot>, i: usize, new: Slot) {
        if i == slots.len() {
            slots.push(new);
            return;
        }
        let old = std::mem::replace(&mut slots[i], new);
        if !self.pending(i) || self.policy == Policy::Eager {
            return;
        }
        use std::collections::hash_map::Entry;
        match self.before.entry(i) {
            Entry::Vacant(e) => {
                e.insert(Old::Whole(old));
            }
            Entry::Occupied(mut e) => {
                if matches!(e.get(), Old::Delta(_)) {
                    let Old::Delta(delta) = std::mem::replace(e.get_mut(), Old::Whole(None)) else {
                        unreachable!()
                    };
                    let mut row = old.expect("delta requires same live row until replacement");
                    delta.restore(make_writable(&mut row, &mut self.copied), &mut self.copied);
                    e.insert(Old::Whole(Some(row)));
                }
            }
        }
    }
    fn edit(&mut self, slots: &mut [Slot], i: usize, edit: Edit) {
        let Some(shared) = slots[i].as_mut() else {
            return;
        };
        if self.pending(i) && self.policy != Policy::Eager {
            let old = self.before.entry(i).or_insert_with(|| {
                if self.policy == Policy::Row
                    || (self.policy == Policy::Owned && Arc::strong_count(shared) > 1)
                {
                    Old::Whole(Some(shared.clone()))
                } else {
                    Old::Delta(Delta {
                        expiry: shared.expiry,
                        cells: vec![],
                    })
                }
            });
            if let (Old::Delta(delta), Edit::Patch { offset, len, .. }) = (&mut *old, edit) {
                let lo = offset / BLOCK;
                let hi = (offset + len - 1) / BLOCK;
                let (first, past) = delta.bounds(lo, hi);
                let distinct = delta.cells.len() + hi - lo + 1 - (past - first);
                // Promote according to unique blocks, including overlapping writes.
                if matches!(self.policy, Policy::Hybrid | Policy::Owned)
                    && distinct * std::mem::size_of::<Cell>() >= shared.data.len() / 2
                {
                    if delta.cells.is_empty() && delta.expiry == shared.expiry {
                        *old = Old::Whole(Some(shared.clone()));
                    } else {
                        let mut frozen = (**shared).clone();
                        self.copied += frozen.data.len() as u64;
                        let Old::Delta(delta) = std::mem::replace(old, Old::Whole(None)) else {
                            unreachable!()
                        };
                        delta.restore(&mut frozen, &mut self.copied);
                        *old = Old::Whole(Some(Arc::new(frozen)));
                    }
                } else {
                    delta.capture(&shared.data, lo, hi, first, &mut self.copied);
                }
            }
        }
        let row = make_writable(shared, &mut self.copied);
        match edit {
            Edit::Patch { offset, len, byte } => row.data[offset..offset + len].fill(byte),
            Edit::Expiry(t) => row.expiry = t,
        }
    }
    fn swap_delete(&mut self, slots: &mut Vec<Slot>, i: usize) {
        let last = slots.len() - 1;
        if i != last {
            let moved = slots[last].clone();
            self.replace(slots, i, moved);
        }
        self.replace(slots, last, None);
        slots.pop();
    }
    fn take_chunk(
        &mut self,
        slots: &[Slot],
        batch: &mut Vec<(Arc<Row>, Option<Delta>)>,
        count: usize,
    ) {
        let stop = self.end.min(self.frontier.saturating_add(count));
        for i in self.frontier..stop {
            let (shared, delta) = if self.policy == Policy::Eager {
                (self.roots[i].take(), None)
            } else {
                match self.before.remove(&i) {
                    Some(Old::Whole(saved)) => (saved, None),
                    Some(Old::Delta(delta)) => {
                        (Some(slots[i].as_ref().unwrap().clone()), Some(delta))
                    }
                    None => (slots[i].clone(), None),
                }
            };
            if let Some(shared) = shared {
                batch.push((shared, delta))
            }
        }
        self.frontier = stop;
    }
    fn emit(&mut self, slots: &[Slot], output: &mut Vec<u8>, count: usize) {
        let mut batch = Vec::new();
        self.take_chunk(slots, &mut batch, count);
        drain_output(&mut batch, self.time, output);
    }
}
fn drain_output(batch: &mut Vec<(Arc<Row>, Option<Delta>)>, time: u64, out: &mut Vec<u8>) {
    for (row, delta) in batch.drain(..) {
        encode(&row, delta.as_ref(), time, out);
    }
}
fn make_writable<'a>(shared: &'a mut Arc<Row>, copied: &mut u64) -> &'a mut Row {
    if Arc::strong_count(shared) > 1 {
        *copied += shared.data.len() as u64;
    }
    Arc::make_mut(shared)
}
fn encode(row: &Row, delta: Option<&Delta>, time: u64, out: &mut Vec<u8>) {
    let expiry = delta.map_or(row.expiry, |d| d.expiry);
    if expiry != 0 && expiry <= time {
        return;
    }
    out.extend_from_slice(&(row.key.len() as u64).to_le_bytes());
    out.extend_from_slice(&row.key);
    out.extend_from_slice(&expiry.to_le_bytes());
    out.extend_from_slice(&(row.data.len() as u64).to_le_bytes());
    let mut cursor = 0;
    if let Some(d) = delta {
        for cell in &d.cells {
            let start = cell.id * BLOCK;
            out.extend_from_slice(&row.data[cursor..start]);
            let n = (row.data.len() - start).min(BLOCK);
            out.extend_from_slice(&cell.data[..n]);
            cursor = start + n;
        }
    }
    out.extend_from_slice(&row.data[cursor..]);
}
#[derive(Clone, Copy)]
enum Edit {
    Patch { offset: usize, len: usize, byte: u8 },
    Expiry(u64),
}
fn random(x: &mut u64) -> usize {
    *x ^= *x << 13;
    *x ^= *x >> 7;
    *x ^= *x << 17;
    *x as usize
}
fn make_row(i: usize, len: usize, tick: usize) -> Arc<Row> {
    let mut key = i.to_le_bytes().to_vec();
    key.extend_from_slice(&tick.to_le_bytes());
    let mut data = vec![0; len];
    for (j, b) in data.iter_mut().enumerate() {
        *b = (i.wrapping_mul(67) + j.wrapping_mul(113) + tick) as u8
    }
    Arc::new(Row {
        key: key.into(),
        data,
        expiry: match i % 13 {
            0 => 99,
            1 => 100,
            2 => 101,
            _ => 0,
        },
    })
}
fn baseline(slots: &[Slot], time: u64) -> Vec<u8> {
    let mut out = Vec::new();
    for r in slots.iter().flatten() {
        encode(r, None, time, &mut out)
    }
    out
}
fn verify_image(mut bytes: &[u8], slots: &[Slot], time: u64) {
    fn word(bytes: &mut &[u8]) -> u64 {
        let (raw, rest) = bytes.split_at(8);
        *bytes = rest;
        u64::from_le_bytes(raw.try_into().unwrap())
    }
    for row in slots
        .iter()
        .flatten()
        .filter(|row| row.expiry == 0 || row.expiry > time)
    {
        let n = word(&mut bytes) as usize;
        let (key, rest) = bytes.split_at(n);
        bytes = rest;
        assert_eq!(key, &*row.key);
        assert_eq!(word(&mut bytes), row.expiry);
        let n = word(&mut bytes) as usize;
        let (data, rest) = bytes.split_at(n);
        bytes = rest;
        assert_eq!(data, &row.data);
    }
    assert!(bytes.is_empty());
}
fn check() {
    use std::sync::{Barrier, Mutex};
    use std::thread;
    for p in [
        Policy::Eager,
        Policy::Row,
        Policy::Blocks,
        Policy::Hybrid,
        Policy::Owned,
    ] {
        for seed in 1..=32 {
            let mut state = seed;
            let mut slots: Vec<_> = (0..97)
                .map(|i| {
                    if i % 5 == 0 {
                        None
                    } else {
                        Some(make_row(i, 1 + random(&mut state) % 2048, 0))
                    }
                })
                .collect();
            let copy_slot = |s: &Slot| s.as_ref().map(|r| Arc::new((**r).clone()));
            let mut expected: Vec<_> = slots.iter().map(copy_slot).collect();
            let mut cut = Cut::new(p, &slots, CUT_TIME);
            let image = baseline(&expected, CUT_TIME);
            verify_image(&image, &expected, CUT_TIME);
            let mut out = Vec::new();
            for t in 1..=1500 {
                let i = random(&mut state) % slots.len();
                match random(&mut state) % 10 {
                    9 if slots.len() > 4 => {
                        cut.swap_delete(&mut slots, i);
                        expected.swap_remove(i);
                    }
                    0 => {
                        cut.replace(&mut slots, i, None);
                        expected[i] = None
                    }
                    1 | 2 => {
                        let row = Some(make_row(i, 1 + random(&mut state) % 1000, t));
                        cut.replace(&mut slots, i, row.clone());
                        expected[i] = copy_slot(&row);
                    }
                    3 => {
                        let n = slots.len();
                        let row = Some(make_row(n, t % 32 + 1, t));
                        cut.replace(&mut slots, n, row.clone());
                        expected.push(copy_slot(&row));
                    }
                    4 => {
                        let t = 90 + random(&mut state) as u64 % 31;
                        cut.edit(&mut slots, i, Edit::Expiry(t));
                        if let Some(v) = &mut expected[i] {
                            Arc::make_mut(v).expiry = t
                        }
                    }
                    _ => {
                        if let Some(row) = &slots[i] {
                            let off = random(&mut state) % row.data.len();
                            let len = 1 + random(&mut state) % (row.data.len() - off);
                            let byte = t as u8;
                            cut.edit(
                                &mut slots,
                                i,
                                Edit::Patch {
                                    offset: off,
                                    len,
                                    byte,
                                },
                            );
                            Arc::make_mut(expected[i].as_mut().unwrap()).data[off..off + len]
                                .fill(byte);
                        }
                    }
                }
                if t % 20 == 0 {
                    cut.emit(&slots, &mut out, random(&mut state) % 4)
                }
            }
            cut.emit(&slots, &mut out, usize::MAX);
            assert_eq!(out, image);
            assert_eq!(slots, expected);
            assert!(cut.before.is_empty());
            let mut cancel = Cut::new(p, &slots, CUT_TIME);
            cancel.edit(&mut slots, 0, Edit::Expiry(97));
            drop(cancel);
            let mut again = Cut::new(p, &slots, 95);
            let mut out = Vec::new();
            again.emit(&slots, &mut out, usize::MAX);
            assert_eq!(out, baseline(&slots, 95));
        }
        let rows: Vec<_> = (0..256).map(|i| Some(make_row(i, 257, 0))).collect();
        let original = baseline(&rows, CUT_TIME);
        let cut = Cut::new(p, &rows, CUT_TIME);
        let store = Mutex::new((rows, cut));
        let barrier = Barrier::new(2);
        thread::scope(|scope| {
            scope.spawn(|| {
                barrier.wait();
                for t in 0..4096 {
                    let mut g = store.lock().unwrap();
                    let (slots, cut) = &mut *g;
                    // Two-slot update is one serialized state transition.
                    for i in [t % 128, t % 128 + 128] {
                        cut.edit(
                            slots,
                            i,
                            Edit::Patch {
                                offset: t % 256,
                                len: 1,
                                byte: t as u8,
                            },
                        );
                    }
                    drop(g);
                    thread::yield_now();
                }
            });
            barrier.wait();
            let mut out = Vec::new();
            for _ in 0..256 {
                let mut g = store.lock().unwrap();
                let (slots, cut) = &mut *g;
                let mut batch = Vec::new();
                cut.take_chunk(slots, &mut batch, 1);
                drop(g);
                thread::yield_now();
                drain_output(&mut batch, CUT_TIME, &mut out);
            }
            assert_eq!(out, original);
        });
    }
    println!("ok: five policies, 32 differential histories x 1500 transitions, cancel/recut, two threads");
}
#[cfg(target_os = "linux")]
fn cpu_ns() -> u64 {
    #[repr(C)]
    struct Timespec {
        sec: std::ffi::c_long,
        ns: std::ffi::c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: std::ffi::c_int, ts: *mut Timespec) -> std::ffi::c_int;
    }
    let mut ts = Timespec { sec: 0, ns: 0 };
    // CLOCK_PROCESS_CPUTIME_ID on Linux, on this process only.
    assert_eq!(unsafe { clock_gettime(2, &mut ts) }, 0);
    ts.sec as u64 * 1_000_000_000 + ts.ns as u64
}
#[cfg(not(target_os = "linux"))]
fn cpu_ns() -> u64 {
    0
}
fn hwm_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines().find_map(|l| {
                if l.starts_with("VmHWM:") {
                    l.split_whitespace().nth(1)?.parse().ok()
                } else {
                    None
                }
            })
        })
        .unwrap_or(0)
}
fn bench(policy: &str, work: &str, seed: u64) {
    let p = Policy::parse(policy);
    let (n, size, writes, cycles) = match work {
        "idle" => (32768, 64, 0, 8),
        "short" => (32768, 64, 65536, 6),
        "scatter" => (4096, 4096, 65536, 6),
        "sparse" | "dense" | "churn" | "behind" | "replace" | "pinned" => (4096, 4096, 8192, 8),
        "large" => (256, 65536, 2048, 12),
        _ => panic!("unknown workload"),
    };
    let mut state = seed;
    let mut slots: Vec<_> = (0..n).map(|i| Some(make_row(i, size, 0))).collect();
    let mut out = Vec::with_capacity(n * (size + 40)); // every variant uses the same output sink
    let mut samples = Vec::new();
    let mut peak_before = 0usize;
    let mut copied = 0u64;
    let mut capture = 0;
    let mut scan = 0;
    let mut handoff = 0;
    let mut batch_rows = Vec::with_capacity(n / 64);
    let mut elapsed = 0;
    let mut cpu = 0;
    let mut digest = 0u64;
    let initial_hwm = hwm_kib();
    for cycle in 0..cycles {
        out.clear();
        let c = cpu_ns();
        let start = Instant::now();
        let pins = if work == "pinned" {
            slots.clone()
        } else {
            Vec::new()
        };
        let cap = Instant::now();
        let mut cut = Cut::new(p, &slots, CUT_TIME);
        capture += cap.elapsed().as_nanos() as u64;
        for batch in 0..64usize {
            // Detached rows stay alive for a writer batch, including after their slots have been scanned.
            if work == "behind" {
                let a = Instant::now();
                cut.take_chunk(&slots, &mut batch_rows, n / 64);
                handoff += a.elapsed().as_nanos() as u64
            }
            for w in batch * writes / 64..(batch + 1) * writes / 64 {
                let x = random(&mut state);
                let i = if work == "behind" {
                    x % ((batch + 1) * n / 64)
                } else if work == "scatter" {
                    n - 64 + x % 64
                } else {
                    x % n
                };
                let choice = random(&mut state);
                let sample = (w.wrapping_mul(0x9e3779b1).wrapping_add(cycle * 19) >> 5) & 3 == 0;
                let a = sample.then(Instant::now);
                if work == "replace" {
                    cut.replace(
                        &mut slots,
                        i,
                        Some(make_row(i, size, w + cycle * writes + 1)),
                    )
                } else if work == "churn" && choice % 4 == 0 {
                    cut.replace(
                        &mut slots,
                        i,
                        if choice % 8 == 0 {
                            None
                        } else {
                            Some(make_row(i, size, w + cycle * writes + 1))
                        },
                    );
                } else if work == "churn" && choice % 4 == 1 {
                    cut.edit(&mut slots, i, Edit::Expiry((choice % 130) as u64));
                } else if slots[i].is_some() {
                    let len = if work == "dense" { size / 2 } else { 1 };
                    let off = (choice >> 3) % (size - len + 1);
                    cut.edit(
                        &mut slots,
                        i,
                        Edit::Patch {
                            offset: off,
                            len,
                            byte: w as u8,
                        },
                    );
                }
                if let Some(a) = a {
                    samples.push(a.elapsed().as_nanos() as u64)
                }
            }
            peak_before = peak_before.max(cut.before.len());
            let a = Instant::now();
            drain_output(&mut batch_rows, CUT_TIME, &mut out);
            scan += a.elapsed().as_nanos() as u64;
            if work != "behind" {
                let a = Instant::now();
                cut.take_chunk(&slots, &mut batch_rows, n / 64);
                handoff += a.elapsed().as_nanos() as u64
            }
        }
        let a = Instant::now();
        drain_output(&mut batch_rows, CUT_TIME, &mut out);
        scan += a.elapsed().as_nanos() as u64;
        drop(pins);
        copied += cut.copied;
        drop(cut);
        black_box(out.as_slice());
        elapsed += start.elapsed().as_nanos() as u64;
        cpu += cpu_ns() - c;
        // Untimed, all serialized bytes influence the digest.
        for &b in &out {
            digest = digest.wrapping_mul(1099511628211) ^ u64::from(b)
        }
    }
    samples.sort_unstable();
    let p99 = if samples.is_empty() {
        0
    } else {
        samples[(samples.len() * 99).div_ceil(100) - 1]
    };
    println!("{work},{policy},{seed},{cycles},{writes},{elapsed},{cpu},{capture},{handoff},{scan},{p99},{copied},{peak_before},{initial_hwm},{},{digest}",hwm_kib());
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.len() == 1 || args[1] == "check" {
        check()
    } else {
        bench(&args[1], &args[2], args[3].parse().unwrap())
    }
}
