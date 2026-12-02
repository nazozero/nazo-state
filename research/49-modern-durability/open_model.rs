// Standalone logical model. One element is one complete, validated frame.
// A cut is an exclusive local frame boundary in its registered file generation.
// There is no compaction or physical I/O here. All operations in a good history
// have passed their relevant media barrier before they become visible.
type State = [Option<u16>; 2];
type Cuts = [usize; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Local {
    key: usize,
    after: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Decision {
    Open,
    // Both keys participate. Absolute results, with None meaning deletion.
    Cross(State),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Fence {
    cuts: Cuts,
    decision: Decision,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
struct Disk {
    locals: [Vec<Local>; 2],
    fences: Vec<Fence>,
}

#[derive(Debug, PartialEq, Eq)]
enum RecoveryError {
    CutPastEnd,
    CutRegressed,
}

impl Disk {
    fn ends(&self) -> Cuts {
        [self.locals[0].len(), self.locals[1].len()]
    }

    fn fence(&mut self, decision: Decision) {
        self.fences.push(Fence {
            cuts: self.ends(),
            decision,
        });
    }

    fn local(&mut self, seed: usize, key: usize, after: Option<u16>) {
        // Two representative routing assignments. No production hash assumptions.
        let home = key ^ seed;
        self.locals[home].push(Local { key, after });
    }
}

fn recover(disk: &Disk, lane_order: [usize; 2]) -> Result<State, RecoveryError> {
    let mut state = [None; 2];
    let mut cursor = [0; 2];
    let mut consume = |cuts: Cuts, state: &mut State| -> Result<(), RecoveryError> {
        for lane in lane_order {
            let end = cuts[lane];
            if end < cursor[lane] {
                return Err(RecoveryError::CutRegressed);
            }
            if end > disk.locals[lane].len() {
                return Err(RecoveryError::CutPastEnd);
            }
            for local in &disk.locals[lane][cursor[lane]..end] {
                state[local.key] = local.after;
            }
            cursor[lane] = end;
        }
        Ok(())
    };
    // Stream order, including distinct decisions with identical local cuts.
    for fence in &disk.fences {
        consume(fence.cuts, &mut state)?;
        if let Decision::Cross(after) = fence.decision {
            state = after;
        }
    }
    consume(disk.ends(), &mut state)?;
    Ok(state)
}

#[derive(Clone, Copy)]
enum Op {
    Put(usize),
    Erase(usize),
    Cross,
}

fn execute(disk: &mut Disk, seed: usize, state: &mut State, op: Op, step: u16) {
    match op {
        Op::Put(key) => {
            let after = Some(10 + step);
            disk.local(seed, key, after);
            state[key] = after;
        }
        Op::Erase(key) => {
            disk.local(seed, key, None);
            state[key] = None;
        }
        Op::Cross => {
            // Compute once, reading both keys. Recovery only applies the result.
            let after = [Some(state[1].unwrap_or(0) + step + 1), state[0]];
            disk.fence(Decision::Cross(after));
            *state = after;
        }
    }
}

fn check(disk: &Disk, expected: State, count: &mut usize) {
    for lane_order in [[0, 1], [1, 0]] {
        assert_eq!(recover(disk, lane_order), Ok(expected));
        *count += 1;
    }
}

fn exhaustive() -> (usize, usize) {
    let operations = [Op::Put(0), Op::Put(1), Op::Erase(0), Op::Erase(1), Op::Cross];
    let mut traces = 0;
    let mut checks = 0;
    // Every 4-op history. At each of 3 gaps, continue, OPEN same seed,
    // or OPEN opposite seed. Check old and new states at each boundary.
    for initial_seed in 0..2 {
        for op_code in 0..5usize.pow(4) {
            for gap_code in 0..3usize.pow(3) {
                let (mut ops, mut gaps) = (op_code, gap_code);
                let mut disk = Disk::default();
                let mut state = [None; 2];
                let mut seed = initial_seed;
                for step in 0..4 {
                    if step != 0 {
                        let gap = gaps % 3;
                        gaps /= 3;
                        if gap != 0 {
                            disk.fence(Decision::Open);
                            check(&disk, state, &mut checks);
                            if gap == 2 {
                                seed ^= 1;
                            }
                        }
                    }
                    execute(&mut disk, seed, &mut state, operations[ops % 5], step);
                    ops /= 5;
                    check(&disk, state, &mut checks);
                }
                traces += 1;
            }
        }
    }
    (traces, checks)
}

fn no_open_witness() {
    let mut first = Disk::default();
    first.local(0, 0, Some(11));
    first.local(1, 0, Some(22));
    let mut second = Disk::default();
    second.local(1, 0, Some(22));
    second.local(0, 0, Some(11));
    assert_eq!(first, second);
    assert_eq!(recover(&first, [0, 1]), Ok([Some(22), None]));
    assert_eq!(recover(&first, [1, 0]), Ok([Some(11), None]));
    // Same image, required answers are 22 for first and 11 for second.
}

fn open_barriers() {
    let mut old = Disk::default();
    old.local(0, 0, Some(11)); // acknowledged before the process stopped
    let mut os_cache = old.clone();
    os_cache.local(0, 1, Some(33)); // valid and readable; not yet stable

    // Crash during open before barriers. Both old tail survival outcomes
    // are admissible, because 33 was never acknowledged or published.
    assert_eq!(recover(&old, [1, 0]), Ok([Some(11), None]));
    assert_eq!(recover(&os_cache, [1, 0]), Ok([Some(11), Some(33)]));

    // Faulty implementation syncs only the cross stream OPEN, then allows
    // a new local ACK on lane 0 (key 1, new seed 1). Lane 1's old tail is
    // lost on power failure. A synchronized lane 0 cannot repair lane 1.
    let mut bad = old.clone();
    bad.fences.push(Fence { cuts: os_cache.ends(), decision: Decision::Open });
    bad.local(1, 1, Some(77));
    assert_eq!(recover(&bad, [0, 1]), Err(RecoveryError::CutPastEnd));

    // Correct implementation syncs every referenced prior prefix first.
    // If the OPEN write is absent/ends in an incomplete final frame, the
    // valid-frame parser supplies precisely this pre-OPEN image.
    let previous_synced = os_cache;
    let pre = [Some(11), Some(33)];
    let mut checks = 0;
    check(&previous_synced, pre, &mut checks);
    let mut with_open = previous_synced.clone();
    with_open.fence(Decision::Open);
    check(&with_open, pre, &mut checks); // complete OPEN may survive before ACK

    // If new writes are admitted before OPEN itself is stable, media can
    // retain both local writes and omit OPEN. Wrong value for key 0 can win.
    let mut early_ack = previous_synced.clone();
    early_ack.local(1, 0, Some(22));
    assert_eq!(recover(&early_ack, [1, 0]), Ok([Some(11), Some(33)]));

    // After OPEN is stable, a new write using the opposite route is safe.
    with_open.local(1, 0, Some(22));
    check(&with_open, [Some(22), Some(33)], &mut checks);
    assert_eq!(checks, 6);
}

fn equal_cuts_and_read_only() {
    let mut disk = Disk::default();
    disk.local(0, 0, Some(7));
    // A read-only open accepts no writes and needs no new routing epoch.
    let original = disk.clone();
    for _ in 0..3 {
        assert_eq!(recover(&disk, [1, 0]), Ok([Some(7), None]));
    }
    assert_eq!(disk, original);

    // Repeated writable opens with zero intervening writes are valid.
    // OPEN and two distinct transactions can all have the very same cuts.
    disk.fence(Decision::Open);
    disk.fence(Decision::Open);
    disk.fence(Decision::Cross([Some(1), None]));
    disk.fence(Decision::Cross([None, Some(2)]));
    assert!(disk.fences.iter().all(|f| f.cuts == [1, 0]));
    let mut checks = 0;
    check(&disk, [None, Some(2)], &mut checks);
    disk.fences[3].cuts = [0, 0];
    assert_eq!(recover(&disk, [1, 0]), Err(RecoveryError::CutRegressed));
}

fn main() {
    let (traces, checks) = exhaustive();
    assert_eq!(traces, 33_750);
    assert_eq!(checks, 405_000);
    println!("complete stable histories={traces}; prefix recoveries across both lane orders={checks}; all matched");
    no_open_witness();
    println!("missing OPEN: identical files require opposite last values 11 and 22");
    open_barriers();
    println!("visible but unstable old tail: early OPEN makes recovery fail closed after an independent new ACK");
    println!("unstable OPEN: admitting new writes early recovers stale value 11 instead of 22");
    println!("old prefixes synced, then OPEN synced: both crash-side prefix outcomes and new writes matched");
    equal_cuts_and_read_only();
    println!("read-only opens, repeated zero-write opens, equal-cut cross-order, regressing cut rejection: passed");
    println!("scope: two logical keys/lanes, frame-index cuts, one registered file generation, prefix-preserving persistence; no physical fsync/CRC/Serde/checkpoint/reclamation/RTO or benchmark");
}
