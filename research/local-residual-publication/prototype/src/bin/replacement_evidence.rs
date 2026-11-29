#![forbid(unsafe_code)]
//! Fixed visible scalar replacement evidence, distinct from permutation swaps.
use residual_publication_research::anchor::*;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

fn next(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn observation(
    id: usize,
    vertex: usize,
    value: u16,
    call: usize,
    response: usize,
    c: ReadCost,
) -> String {
    format!(
        "{{\"id\":{id},\"kind\":\"read\",\"vertex\":{},\"result\":{value},\"call\":{call},\"return\":{response},\"cost\":{{\"raw\":{},\"anchor\":{},\"hint\":{},\"descriptor\":{},\"rmw\":{},\"retries\":{},\"attempts\":{}}}}}",
        vertex - 1,
        c.raw_loads,
        c.anchor_loads,
        c.hint_loads,
        c.descriptor_loads,
        c.rmw,
        c.retries,
        c.attempts
    )
}

fn change(id: usize, vertex: usize, value: u16, call: usize, response: usize) -> String {
    format!(
        "{{\"id\":{id},\"kind\":\"replace\",\"vertex\":{},\"new_value\":{value},\"call\":{call},\"return\":{response}}}",
        vertex - 1
    )
}

struct Slot<'a> {
    reader: &'a Reader<0>,
    attempt: Option<ReadAttempt<'a, 0>>,
    vertex: usize,
    id: usize,
    call: usize,
    done: bool,
}

impl Slot<'_> {
    fn step(&mut self, time: &mut usize, operations: &mut Vec<String>) {
        if self.done {
            return;
        }
        *time += 1;
        if self.attempt.is_none() {
            self.call = *time;
            self.attempt = Some(self.reader.start(self.vertex));
            return;
        }
        let attempt = self.attempt.as_mut().unwrap();
        if let ReadStep::Complete { value } = attempt.step() {
            operations.push(observation(
                self.id,
                self.vertex,
                value,
                self.call,
                *time,
                attempt.cost(),
            ));
            self.done = true;
        }
    }
}

fn scheduled(seed: usize) {
    let (mut writer, reader) = new_balanced(&[1, 2, 4, 8]);
    let mut rng = seed as u64;
    let mut time = 0;
    let mut operations = Vec::new();
    let mut slots = [
        Slot {
            reader: &reader,
            attempt: None,
            vertex: 1 + seed % 4,
            id: 10,
            call: 0,
            done: false,
        },
        Slot {
            reader: &reader,
            attempt: None,
            vertex: 1 + (seed + 2) % 4,
            id: 11,
            call: 0,
            done: false,
        },
    ];
    slots[0].step(&mut time, &mut operations);
    slots[0].step(&mut time, &mut operations);
    for (id, (vertex, value)) in [(2, 17), (4, 0), (1, 33)].into_iter().enumerate() {
        time += 1;
        let call = time;
        let mut repair = writer.begin_replace(vertex, value).unwrap();
        let mut steps = 0;
        loop {
            steps += 1;
            assert!(steps < 1000);
            match next(&mut rng) % 3 {
                0 if !seed.is_multiple_of(4) || id >= 2 => {
                    slots[0].step(&mut time, &mut operations)
                }
                1 if seed.is_multiple_of(2) || slots[0].done => {
                    slots[1].step(&mut time, &mut operations)
                }
                _ => {
                    time += 1;
                    if repair.step().is_none() {
                        break;
                    }
                }
            }
        }
        operations.push(change(id, vertex, value, call, time));
    }
    for slot in &mut slots {
        while !slot.done {
            slot.step(&mut time, &mut operations);
        }
    }
    println!(
        "{{\"name\":\"replacement-scheduled-{seed}\",\"initial\":[1,2,4,8],\"hidden_root_excluded\":true,\"operations\":[{}]}}",
        operations.join(",")
    );
}

fn threaded(seed: usize) {
    let (mut writer, reader) = new_balanced(&[1, 2, 4, 8]);
    let clock = AtomicU64::new(0);
    let tick = || clock.fetch_add(1, SeqCst) as usize;
    let operations = std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            let mut observations = Vec::new();
            for (id, vertex) in [(10, 1 + seed % 4), (11, 1 + (seed + 1) % 4)] {
                let call = tick();
                std::thread::yield_now();
                let (value, cost) = reader.read(vertex);
                observations.push(observation(id, vertex, value, call, tick(), cost));
            }
            observations
        });
        let b = scope.spawn(|| {
            let mut observations = Vec::new();
            for (id, vertex) in [(12, 1 + (seed + 2) % 4), (13, 1 + (seed + 3) % 4)] {
                let call = tick();
                std::thread::yield_now();
                let (value, cost) = reader.read(vertex);
                observations.push(observation(id, vertex, value, call, tick(), cost));
            }
            observations
        });
        let mut operations = Vec::new();
        for (id, (vertex, value)) in [(2, 17), (4, 0), (1, 33)].into_iter().enumerate() {
            let call = tick();
            let mut repair = writer.begin_replace(vertex, value).unwrap();
            while repair.step().is_some() {
                std::thread::yield_now();
            }
            operations.push(change(id, vertex, value, call, tick()));
        }
        operations.extend(a.join().unwrap());
        operations.extend(b.join().unwrap());
        operations
    });
    println!(
        "{{\"name\":\"replacement-threaded-{seed}\",\"initial\":[1,2,4,8],\"hidden_root_excluded\":true,\"operations\":[{}]}}",
        operations.join(",")
    );
}

fn costs() {
    let mut cases = Vec::new();
    for n in [4, 16, 64, 256] {
        let mut expected: Vec<u16> = (1..=n).map(|x| x as u16).collect();
        let (mut writer, reader) = new_balanced(&expected);
        let mut rng = 731;
        let (mut installs, mut commits, mut raw, mut extra, mut operands) = (0, 0, 0, 0, 0);
        for _ in 0..128 {
            let v = 1 + next(&mut rng) as usize % n;
            let value = next(&mut rng) as u16;
            let c = writer.replace(v, value).unwrap();
            expected[v - 1] = value;
            installs += c.precommit_stores + c.anchor_commit_stores;
            commits += c.anchor_commit_stores;
            operands += c.operand_loads;
            assert_eq!(
                c.settlement_stores + c.route_preflight_steps + c.path_capacity_words,
                0
            );
            for (i, &value) in expected.iter().enumerate() {
                let (observed, cost) = reader.read(i + 1);
                assert_eq!(observed, value);
                assert_eq!(cost.anchor_loads + cost.retries, 0);
                raw += cost.raw_loads;
                extra += cost.anchor_loads;
            }
        }
        cases.push(format!("{{\"visible_vertices\":{n},\"encoded_vertices\":{},\"requests\":128,\"data_stores_including_commit\":{installs},\"commits_included\":{commits},\"separate_publication_stores\":0,\"settlement_stores\":0,\"preflight_steps\":0,\"dynamic_path_words\":0,\"operand_loads\":{operands},\"visible_reader_calls\":{},\"raw_loads\":{raw},\"extra_anchor_loads\":{extra},\"shared_atomic_payload_bytes\":{}}}",
            n + 1, n * 128, reader.shared_scalar_bytes()));
    }
    println!(
        "{{\"schema\":1,\"scope\":\"fixed-capacity scalar replacement, root0 unobserved; counts, not timing\",\"cases\":[{}]}}",
        cases.join(",")
    );
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("histories") => {
            for seed in 1..=64 {
                scheduled(seed);
            }
            for seed in 0..16 {
                threaded(seed);
            }
        }
        Some("costs") => costs(),
        _ => panic!("usage: replacement_evidence histories|costs"),
    }
}
