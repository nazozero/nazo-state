//! Exact-deadline component benchmark. No engine-wide performance claim follows.
//!
//! Each scenario is generated once, then replayed unchanged by every algorithm.
//! An independent Vec model computes every expected collection set. Before any
//! timed run of a scenario, every algorithm's instrumented replay is checked
//! against those sets and the final model state. Timed runs use Index::<false>.
//!
//! Setup (index construction and output reservation) is measured separately.
//! elapsed_ns includes ALL foreground updates, ALL cleanup, dispatch, clocks,
//! output clearing and an order-independent checksum of emitted slots. set_ns
//! times whole update batches; cleanup_ns times collect calls. max_cleanup_ns
//! is a per-call diagnostic, not a sampled percentile. Checksum/final-state
//! validation is not a substitute for the untimed exact-set validation.
//! Sparse has a single set between sweeps, so its set_ns is clock-dominated
//! diagnostic instrumentation, not primitive update latency. Final drainage is
//! separately measured at NEVER-1; lifecycle_ns = elapsed_ns + drain_ns exposes
//! maintenance deferred beyond the active trace. Drain work counters are separate.
//!
//! --ops is an upper bound on explicit set + collect calls per scenario, not a
//! bound on internal scan/repair work. --sweeps caps cleanup calls so sparse
//! scenarios do not accidentally become hours of scanning. Actual call counts
//! are in every CSV row. The common trace, reference outputs and output buffer
//! are benchmark infrastructure; metadata_bytes is index metadata only.

use deadline_lab::{Index, Kind, NEVER, Work};
use std::hint::black_box;
use std::time::Instant;

const SCENARIOS: [&str; 11] = [
    "sparse",
    "dense_renew",
    "hot_renew",
    "mass_expiry",
    "mixed",
    "stale_clustered",
    "stale_scattered",
    "long_pause",
    "sparse_occupancy",
    "poisoned_epoch",
    "cold_anchor",
];
const FAR: u64 = 1 << 60;
const FIRST: u64 = 10;
const GROUP: usize = 64;

struct Config {
    n: usize,
    reps: usize,
    ops: usize,
    sweeps: usize,
    seed: u64,
    scenario: Option<String>,
}

impl Config {
    fn parse() -> Result<Option<Self>, String> {
        let mut c = Self {
            n: 65_536,
            reps: 11,
            ops: 1_048_576,
            sweeps: 64,
            seed: 0x6e61_7a6f_7374_6174,
            scenario: None,
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            if arg == "--help" || arg == "-h" {
                println!(
                    "deadline-lab bench [--n 65536] [--reps 11] [--ops 1048576]\n\
                     [--sweeps 64] [--seed {}] [--scenario NAME|all]\n\n\
                     Scenarios: {}\n\
                     --ops bounds explicit set+collect calls, not internal work.\n\
                     --sweeps caps collections; CSV records actual work/call counts.\n\
                     Require --ops >= n + 1; poisoned_epoch (including all) needs\n\
                     --ops >= n + ceil(n/64) + 1. CSV is on stdout;\n\
                     validation/progress messages are on stderr. No counters run\n\
                     in the timed index. Algorithm order rotates every repetition.",
                    c.seed,
                    SCENARIOS.join(", ")
                );
                return Ok(None);
            }
            let value = args
                .next()
                .ok_or_else(|| format!("missing value for {arg}"))?;
            match arg.as_str() {
                "--n" => c.n = number(&arg, &value)?,
                "--reps" => c.reps = number(&arg, &value)?,
                "--ops" => c.ops = number(&arg, &value)?,
                "--sweeps" => c.sweeps = number(&arg, &value)?,
                "--seed" => c.seed = number(&arg, &value)?,
                "--scenario" if value == "all" => c.scenario = None,
                "--scenario" if SCENARIOS.contains(&value.as_str()) => c.scenario = Some(value),
                "--scenario" => return Err(format!("unknown scenario: {value}")),
                _ => return Err(format!("unknown argument: {arg}")),
            }
        }
        if c.n == 0 || c.reps == 0 || c.sweeps == 0 || c.ops <= c.n {
            return Err("require n > 0, reps > 0, sweeps > 0, ops >= n + 1".into());
        }
        // Trace construction uses finite logical ticks, not the NEVER sentinel.
        if c.ops as u128 + c.sweeps as u128 + c.n as u128 >= FAR as u128 / 2 {
            return Err("operation counts exceed the finite logical-tick range".into());
        }
        if c.scenario.as_deref().is_none_or(|s| s == "poisoned_epoch")
            && c.ops < c.n + c.n.div_ceil(GROUP) + 1
        {
            return Err(
                "poisoned_epoch requires ops >= n + ceil(n/64) + 1 for one full cycle".into(),
            );
        }
        Ok(Some(c))
    }
}

fn number<T: std::str::FromStr>(arg: &str, value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("invalid value for {arg}: {value}"))
}

#[derive(Clone, Copy)]
struct Set {
    slot: usize,
    deadline: u64,
}

enum Step {
    Set(Vec<Set>),
    Collect(u64),
}

struct Trace {
    initial: Vec<u64>,
    steps: Vec<Step>,
}

#[derive(Default)]
struct Counts {
    sets: u64,
    renewals: u64,
    shortenings: u64,
    unchanged: u64,
    activations: u64,
    cancellations: u64,
    collections: u64,
    removed: u64,
}

struct Expected {
    collections: Vec<Vec<usize>>,
    final_state: Vec<u64>,
    drain: Vec<usize>,
    counts: Counts,
    trace_digest: u64,
    output_digest: u64,
    drain_digest: u64,
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        mix(self.0)
    }

    fn slot(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn fold(acc: u64, value: u64) -> u64 {
    mix(acc ^ value.wrapping_add(0x9e37_79b9_7f4a_7c15))
}

fn collect_digest(acc: u64, now: u64, slots: &[usize]) -> u64 {
    let sum = slots
        .iter()
        .fold(0u64, |s, &slot| s.wrapping_add(mix(slot as u64)));
    fold(fold(fold(acc, now), slots.len() as u64), sum)
}

fn trace(c: &Config, scenario: &str) -> Trace {
    let mut rng = Rng(c.seed);
    let mut t = Trace {
        initial: vec![FAR; c.n],
        steps: Vec::new(),
    };
    match scenario {
        "sparse" => {
            // One actual expiration per event, all other records far in future.
            for cycle in 0..c.sweeps.min(c.ops / 2) {
                let now = FIRST + cycle as u64;
                t.steps.push(Step::Set(vec![Set {
                    slot: rng.slot(c.n),
                    deadline: now,
                }]));
                t.steps.push(Step::Collect(now));
            }
        }
        "dense_renew" | "mass_expiry" => {
            let cycles = c.sweeps.min(c.ops / (c.n + 1));
            if scenario == "dense_renew" {
                t.initial.fill(FIRST);
            }
            for cycle in 0..cycles {
                let now = FIRST + cycle as u64;
                let deadline = if scenario == "dense_renew" {
                    now + 1
                } else {
                    now
                };
                t.steps.push(Step::Set(
                    (0..c.n).map(|slot| Set { slot, deadline }).collect(),
                ));
                t.steps.push(Step::Collect(now));
            }
        }
        "hot_renew" => {
            t.initial[0] = FIRST;
            let cycles = c.sweeps.min(c.ops / 2);
            let sets = c.ops - cycles;
            let mut now = FIRST;
            for cycle in 0..cycles {
                let count = sets / cycles + usize::from(cycle < sets % cycles);
                t.steps.push(Step::Set(
                    (1..=count)
                        .map(|offset| Set {
                            slot: 0,
                            deadline: now + offset as u64,
                        })
                        .collect(),
                ));
                t.steps.push(Step::Collect(now));
                now += count as u64;
            }
        }
        "mixed" => {
            for deadline in &mut t.initial {
                *deadline = FIRST + rng.next() % 1024;
            }
            let cycles = c.sweeps.min(c.ops / 2);
            let sets = c.ops - cycles;
            for cycle in 0..cycles {
                let now = FIRST + cycle as u64 * 32;
                let count = sets / cycles + usize::from(cycle < sets % cycles);
                let updates = (0..count)
                    .map(|_| {
                        let slot = rng.slot(c.n);
                        let choice = rng.next();
                        let deadline = match choice % 16 {
                            0 => NEVER,
                            1 => now.saturating_sub((choice >> 4) % 8),
                            _ => now + 1 + (choice >> 4) % 1024,
                        };
                        Set { slot, deadline }
                    })
                    .collect();
                t.steps.push(Step::Set(updates));
                t.steps.push(Step::Collect(now));
            }
        }
        "stale_clustered" | "stale_scattered" => {
            // Same m deadlines/updates; only spatial arrangement changes.
            let m = (c.n / 64).max(1);
            let slots: Vec<_> = (0..m)
                .map(|i| {
                    if scenario == "stale_clustered" {
                        i
                    } else {
                        i * c.n / m
                    }
                })
                .collect();
            for &slot in &slots {
                t.initial[slot] = FIRST;
            }
            for cycle in 0..c.sweeps.min(c.ops / (m + 1)) {
                let now = FIRST + cycle as u64;
                t.steps.push(Step::Set(
                    slots
                        .iter()
                        .map(|&slot| Set {
                            slot,
                            deadline: now + 1,
                        })
                        .collect(),
                ));
                t.steps.push(Step::Collect(now));
            }
        }
        "long_pause" => {
            for deadline in &mut t.initial {
                *deadline = FIRST + rng.next() % 1024;
            }
            // No maintenance during the entire update stream. One final sweep
            // observes a mixture of expired, renewed and cancelled records.
            let now = 1_000_000;
            let updates = (0..c.ops - 1)
                .map(|_| {
                    let slot = rng.slot(c.n);
                    let choice = rng.next();
                    let deadline = match choice % 8 {
                        0 => NEVER,
                        1..=3 => FIRST + (choice >> 3) % 1024,
                        _ => now + 1 + (choice >> 3) % 1024,
                    };
                    Set { slot, deadline }
                })
                .collect();
            t.steps.push(Step::Set(updates));
            t.steps.push(Step::Collect(now));
        }
        "sparse_occupancy" => {
            // One active slot per group; every extension covers that group's
            // entire active set. Empty slots still count toward allocated n.
            t.initial.fill(NEVER);
            let slots: Vec<_> = (0..c.n).step_by(GROUP).collect();
            for &slot in &slots {
                t.initial[slot] = FIRST;
            }
            for cycle in 0..c.sweeps.min(c.ops / (slots.len() + 1)) {
                let now = FIRST + cycle as u64;
                t.steps.push(Step::Set(
                    slots
                        .iter()
                        .map(|&slot| Set {
                            slot,
                            deadline: now + 1,
                        })
                        .collect(),
                ));
                t.steps.push(Step::Collect(now));
            }
        }
        "poisoned_epoch" => {
            t.initial.fill(FIRST);
            let groups = c.n.div_ceil(GROUP);
            for cycle in 0..c.sweeps.min(c.ops / (c.n + groups + 1)) {
                let now = FIRST + cycle as u64;
                let mut updates = Vec::with_capacity(c.n + groups);
                for start in (0..c.n).step_by(GROUP) {
                    // The first assignment is a genuine shortening to a due value
                    // before every CURRENT value in the group moves past now.
                    updates.push(Set {
                        slot: start,
                        deadline: now - 1,
                    });
                    updates.extend((start..(start + GROUP).min(c.n)).map(|slot| Set {
                        slot,
                        deadline: now + 1,
                    }));
                }
                t.steps.push(Step::Set(updates));
                t.steps.push(Step::Collect(now));
            }
        }
        "cold_anchor" => {
            t.initial.fill(FIRST);
            let mut renewable = Vec::with_capacity(c.n - c.n.div_ceil(GROUP));
            for start in (0..c.n).step_by(GROUP) {
                let anchor = (start + GROUP).min(c.n) - 1;
                t.initial[anchor] = FAR;
                renewable.extend(start..anchor);
            }
            for cycle in 0..c.sweeps.min(c.ops / (renewable.len() + 1)) {
                let now = FIRST + cycle as u64;
                t.steps.push(Step::Set(
                    renewable
                        .iter()
                        .map(|&slot| Set {
                            slot,
                            deadline: now + 1,
                        })
                        .collect(),
                ));
                t.steps.push(Step::Collect(now));
            }
        }
        _ => unreachable!(),
    }
    t
}

fn reference(t: &Trace) -> Expected {
    let mut state = t.initial.clone();
    let mut expected = Expected {
        collections: Vec::new(),
        final_state: Vec::new(),
        drain: Vec::new(),
        counts: Counts::default(),
        trace_digest: state.iter().copied().fold(0, fold),
        output_digest: 0,
        drain_digest: 0,
    };
    for step in &t.steps {
        match step {
            Step::Set(updates) => {
                expected.trace_digest = fold(expected.trace_digest, 0);
                for update in updates {
                    let old = state[update.slot];
                    let c = &mut expected.counts;
                    c.sets += 1;
                    if old == update.deadline {
                        c.unchanged += 1;
                    } else if update.deadline == NEVER {
                        c.cancellations += 1;
                    } else if old == NEVER {
                        c.activations += 1;
                    } else if update.deadline > old {
                        c.renewals += 1;
                    } else {
                        c.shortenings += 1;
                    }
                    state[update.slot] = update.deadline;
                    expected.trace_digest = fold(
                        fold(expected.trace_digest, update.slot as u64),
                        update.deadline,
                    );
                }
            }
            Step::Collect(now) => {
                expected.trace_digest = fold(fold(expected.trace_digest, 1), *now);
                let mut emitted = Vec::new();
                for (slot, deadline) in state.iter_mut().enumerate() {
                    if *deadline <= *now {
                        emitted.push(slot);
                        *deadline = NEVER;
                    }
                }
                expected.counts.collections += 1;
                expected.counts.removed += emitted.len() as u64;
                expected.output_digest = collect_digest(expected.output_digest, *now, &emitted);
                expected.collections.push(emitted);
            }
        }
    }
    expected.drain = state
        .iter()
        .enumerate()
        .filter_map(|(slot, &deadline)| (deadline != NEVER).then_some(slot))
        .collect();
    expected.drain_digest = collect_digest(0, NEVER - 1, &expected.drain);
    expected.final_state = state;
    expected
}

#[derive(Clone, Copy)]
struct WorkPair {
    active: Work,
    drain: Work,
}

fn validate(kind: Kind, t: &Trace, expected: &Expected) -> WorkPair {
    let mut index = Index::<true>::new(kind, &t.initial);
    let mut output = Vec::with_capacity(t.initial.len());
    let mut event = 0;
    for step in &t.steps {
        match step {
            Step::Set(updates) => {
                for update in updates {
                    index.set(update.slot, update.deadline);
                }
            }
            Step::Collect(now) => {
                output.clear();
                index.collect(*now, &mut output);
                output.sort_unstable();
                assert_eq!(
                    output,
                    expected.collections[event],
                    "exact collection mismatch: kind={}, event={event}, now={now}",
                    kind.name()
                );
                event += 1;
            }
        }
    }
    check_final(&index, expected, kind);
    let active = index.work();
    assert_eq!(
        active.expired,
        expected.counts.removed,
        "expired counter: {}",
        kind.name()
    );
    index.reset_work();
    output.clear();
    index.collect(NEVER - 1, &mut output);
    output.sort_unstable();
    assert_eq!(
        output,
        expected.drain,
        "exact drain mismatch: {}",
        kind.name()
    );
    check_empty(&index, t.initial.len(), kind);
    let drain = index.work();
    assert_eq!(
        drain.expired,
        expected.drain.len() as u64,
        "drain counter: {}",
        kind.name()
    );
    WorkPair { active, drain }
}

fn check_final<const COUNT: bool>(index: &Index<COUNT>, expected: &Expected, kind: Kind) {
    for (slot, &deadline) in expected.final_state.iter().enumerate() {
        assert_eq!(
            index.deadline(slot),
            deadline,
            "final state mismatch: kind={}, slot={slot}",
            kind.name()
        );
    }
}

fn check_empty<const COUNT: bool>(index: &Index<COUNT>, n: usize, kind: Kind) {
    for slot in 0..n {
        assert_eq!(
            index.deadline(slot),
            NEVER,
            "finite slot after drain: kind={}, slot={slot}",
            kind.name()
        );
    }
}

struct Measurement {
    elapsed_ns: u128,
    setup_ns: u128,
    set_ns: u128,
    cleanup_ns: u128,
    max_cleanup_ns: u128,
    initial_metadata_bytes: usize,
    metadata_bytes: usize,
    record_bytes: usize,
    output_bytes: usize,
    digest: u64,
    drain_ns: u128,
    drain_removed: usize,
    drain_digest: u64,
}

fn measure(kind: Kind, t: &Trace, expected: &Expected) -> Measurement {
    let start = Instant::now();
    let mut index = Index::<false>::new(kind, black_box(&t.initial));
    let mut output = Vec::with_capacity(t.initial.len());
    let setup_ns = start.elapsed().as_nanos();
    let mut m = Measurement {
        elapsed_ns: 0,
        setup_ns,
        set_ns: 0,
        cleanup_ns: 0,
        max_cleanup_ns: 0,
        initial_metadata_bytes: index.metadata_bytes(),
        metadata_bytes: index.metadata_bytes(),
        record_bytes: index.record_bytes(),
        output_bytes: output.capacity() * size_of::<usize>(),
        digest: 0,
        drain_ns: 0,
        drain_removed: 0,
        drain_digest: 0,
    };
    let start = Instant::now();
    for step in black_box(&t.steps) {
        match step {
            Step::Set(updates) => {
                let block = Instant::now();
                for update in updates {
                    index.set(update.slot, update.deadline);
                }
                m.set_ns += block.elapsed().as_nanos();
            }
            Step::Collect(now) => {
                output.clear();
                let block = Instant::now();
                index.collect(*now, &mut output);
                let ns = block.elapsed().as_nanos();
                m.cleanup_ns += ns;
                m.max_cleanup_ns = m.max_cleanup_ns.max(ns);
                m.digest = collect_digest(m.digest, *now, black_box(&output));
            }
        }
    }
    black_box(&mut index);
    black_box(m.digest);
    m.elapsed_ns = start.elapsed().as_nanos();

    // Drain immediately, without an intervening full-state validation scan
    // warming the index. The independent pass already checked exact state.
    let drain_start = Instant::now();
    output.clear();
    index.collect(NEVER - 1, &mut output);
    m.drain_removed = output.len();
    m.drain_digest = collect_digest(0, NEVER - 1, black_box(&output));
    black_box(&mut index);
    black_box(m.drain_digest);
    m.drain_ns = drain_start.elapsed().as_nanos();
    // Current layouts never shrink capacity. After final drainage this is the
    // retained peak metadata payload, including growth during activation.
    // It excludes allocator headers and transient realloc overlap.
    m.metadata_bytes = index.metadata_bytes();
    assert_eq!(
        m.digest,
        expected.output_digest,
        "timed digest: {}",
        kind.name()
    );
    assert_eq!(
        m.drain_removed,
        expected.drain.len(),
        "timed drain count: {}",
        kind.name()
    );
    assert_eq!(
        m.drain_digest,
        expected.drain_digest,
        "timed drain digest: {}",
        kind.name()
    );
    check_empty(&index, t.initial.len(), kind);
    m
}

fn run(c: &Config) {
    println!(
        "scenario,kind,n,seed,rep,order,op_budget,sweep_cap,sets,renewals,shortenings,unchanged,activations,cancellations,collections,removed,trace_digest,output_digest,elapsed_ns,setup_ns,set_ns,cleanup_ns,max_cleanup_ns,metadata_bytes,record_bytes,output_bytes,record_reads,record_writes,summary_reads,summary_writes,repairs,certifications,expired,rebuilds,drain_ns,drain_removed,drain_digest,lifecycle_ns,drain_record_reads,drain_record_writes,drain_summary_reads,drain_summary_writes,drain_repairs,drain_certifications,drain_expired,drain_rebuilds,initial_metadata_bytes"
    );
    for (scenario_no, scenario) in SCENARIOS.into_iter().enumerate() {
        if c.scenario.as_deref().is_some_and(|s| s != scenario) {
            continue;
        }
        let t = trace(c, scenario);
        let expected = reference(&t);
        assert!(expected.counts.sets + expected.counts.collections <= c.ops as u64);
        eprintln!(
            "{scenario}: validating all {} algorithms against exact reference sets",
            Kind::ALL.len()
        );
        let work = Kind::ALL.map(|kind| validate(kind, &t, &expected));
        // One full warmup replay per algorithm; its times are discarded.
        for offset in 0..Kind::ALL.len() {
            let kind = Kind::ALL[(scenario_no + offset) % Kind::ALL.len()];
            black_box(measure(kind, &t, &expected));
        }
        eprintln!(
            "{scenario}: measuring {} repetitions, rotating order",
            c.reps
        );
        for rep in 0..c.reps {
            for order in 0..Kind::ALL.len() {
                let at = (scenario_no + rep + order) % Kind::ALL.len();
                let kind = Kind::ALL[at];
                let m = measure(kind, &t, &expected);
                let w = work[at].active;
                let d = work[at].drain;
                let x = &expected.counts;
                println!(
                    "{scenario},{},{},{},{rep},{order},{},{},{},{},{},{},{},{},{},{},{:016x},{:016x},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{:016x},{},{},{},{},{},{},{},{},{},{}",
                    kind.name(),
                    c.n,
                    c.seed,
                    c.ops,
                    c.sweeps,
                    x.sets,
                    x.renewals,
                    x.shortenings,
                    x.unchanged,
                    x.activations,
                    x.cancellations,
                    x.collections,
                    x.removed,
                    expected.trace_digest,
                    m.digest,
                    m.elapsed_ns,
                    m.setup_ns,
                    m.set_ns,
                    m.cleanup_ns,
                    m.max_cleanup_ns,
                    m.metadata_bytes,
                    m.record_bytes,
                    m.output_bytes,
                    w.record_reads,
                    w.record_writes,
                    w.summary_reads,
                    w.summary_writes,
                    w.repairs,
                    w.certifications,
                    w.expired,
                    w.rebuilds,
                    m.drain_ns,
                    m.drain_removed,
                    m.drain_digest,
                    m.elapsed_ns + m.drain_ns,
                    d.record_reads,
                    d.record_writes,
                    d.summary_reads,
                    d.summary_writes,
                    d.repairs,
                    d.certifications,
                    d.expired,
                    d.rebuilds,
                    m.initial_metadata_bytes,
                );
            }
        }
    }
}

fn main() {
    match Config::parse() {
        Ok(Some(c)) => run(&c),
        Ok(None) => {}
        Err(error) => {
            eprintln!("{error}; use --help");
            std::process::exit(2);
        }
    }
}
