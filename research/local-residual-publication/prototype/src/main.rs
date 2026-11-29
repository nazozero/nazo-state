#![forbid(unsafe_code)]
//! Reproducible event histories and operation counts, not a speed benchmark.

use residual_publication_research::*;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

#[derive(Debug)]
struct Operation {
    id: usize,
    kind: &'static str,
    a: usize,
    b: usize,
    value: u16,
    call: usize,
    response: usize,
    cost: ReadCost,
}

impl Operation {
    fn json(&self) -> String {
        let common = format!(
            "\"id\":{},\"kind\":\"{}\",\"call\":{},\"return\":{}",
            self.id, self.kind, self.call, self.response
        );
        if self.kind == "swap" {
            format!("{{{common},\"a\":{},\"b\":{}}}", self.a, self.b)
        } else {
            format!(
                "{{{common},\"vertex\":{},\"result\":{},\"cost\":{}}}",
                self.a,
                self.value,
                read_cost_json(self.cost)
            )
        }
    }
}

fn read_cost_json(c: ReadCost) -> String {
    format!(
        "{{\"raw\":{},\"hint\":{},\"descriptor\":{},\"publication\":{},\"rmw\":{},\"retries\":{},\"attempts\":{}}}",
        c.raw_loads,
        c.hint_loads,
        c.descriptor_loads,
        c.publication_loads,
        c.rmw,
        c.retries,
        c.attempts
    )
}

fn random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

struct ReadSlot<'a> {
    reader: &'a Reader<0>,
    attempt: Option<ReadAttempt<'a, 0>>,
    vertex: usize,
    id: usize,
    call: usize,
    done: bool,
}

impl ReadSlot<'_> {
    fn step(&mut self, decoder: Decoder, time: &mut usize, operations: &mut Vec<Operation>) {
        if self.done {
            return;
        }
        *time += 1;
        if self.attempt.is_none() {
            self.call = *time;
            self.attempt = Some(self.reader.start(self.vertex, decoder));
            return;
        }
        let attempt = self.attempt.as_mut().unwrap();
        if let ReadStep::Complete { value } = attempt.step() {
            operations.push(Operation {
                id: self.id,
                kind: "read",
                a: self.vertex,
                b: 0,
                value,
                call: self.call,
                response: *time,
                cost: attempt.cost(),
            });
            self.done = true;
        }
    }
}

fn scheduled_history(seed: u64, order: Order, cleanup: Cleanup, decoder: Decoder) -> String {
    let (mut writer, reader) = new::<0>(&[1, 2, 4, 8, 15]);
    let mut rng = seed.max(1);
    let mut time = 0;
    let mut operations = Vec::new();
    let mut slots = [
        ReadSlot {
            reader: &reader,
            attempt: None,
            vertex: (seed as usize) % 5,
            id: 10,
            call: 0,
            done: false,
        },
        ReadSlot {
            reader: &reader,
            attempt: None,
            vertex: ((seed as usize) + 2) % 5,
            id: 11,
            call: 0,
            done: false,
        },
    ];
    slots[0].step(decoder, &mut time, &mut operations);
    slots[0].step(decoder, &mut time, &mut operations);
    let pairs = [(2, 4), (0, 3), (1, 4)];
    for (id, (a, b)) in pairs.into_iter().enumerate() {
        time += 1;
        let call = time;
        let mut repair = writer.begin(a, b, order, cleanup).unwrap();
        let mut microsteps = 0;
        loop {
            microsteps += 1;
            assert!(
                microsteps < 1000,
                "bounded deterministic scheduler failed to advance"
            );
            match random(&mut rng) % 3 {
                0 => slots[0].step(decoder, &mut time, &mut operations),
                1 if seed.is_multiple_of(2) || slots[0].done => {
                    slots[1].step(decoder, &mut time, &mut operations)
                }
                _ => {
                    time += 1;
                    if repair.step().is_none() {
                        break;
                    }
                }
            }
        }
        operations.push(Operation {
            id,
            kind: "swap",
            a,
            b,
            value: 0,
            call,
            response: time,
            cost: ReadCost::default(),
        });
    }
    for slot in &mut slots {
        while !slot.done {
            slot.step(decoder, &mut time, &mut operations);
        }
    }
    format!(
        "{{\"name\":\"scheduled-{seed}-{order:?}-{cleanup:?}-{decoder:?}\",\"initial\":[1,2,4,8,15],\"operations\":[{}]}}",
        operations
            .iter()
            .map(Operation::json)
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn threaded_history(seed: usize, order: Order, cleanup: Cleanup) -> String {
    let (mut writer, reader) = new::<0>(&[1, 2, 4, 8, 15]);
    // Instrumentation clock only. These RMWs do not belong to the algorithm and
    // the resulting schedule is not used for hardware performance claims.
    let clock = AtomicU64::new(0);
    let tick = || clock.fetch_add(1, SeqCst) as usize;
    let operations = std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            let mut observations = Vec::new();
            for (id, vertex) in [(10, seed % 5), (11, (seed + 1) % 5)] {
                let call = tick();
                std::thread::yield_now();
                let (value, cost) = reader.read(vertex, Decoder::Settled);
                observations.push(Operation {
                    id,
                    kind: "read",
                    a: vertex,
                    b: 0,
                    value,
                    call,
                    response: tick(),
                    cost,
                });
            }
            observations
        });
        let second = scope.spawn(|| {
            let mut observations = Vec::new();
            for (id, vertex) in [(12, (seed + 2) % 5), (13, (seed + 3) % 5)] {
                let call = tick();
                std::thread::yield_now();
                let (value, cost) = reader.read(vertex, Decoder::Settled);
                observations.push(Operation {
                    id,
                    kind: "read",
                    a: vertex,
                    b: 0,
                    value,
                    call,
                    response: tick(),
                    cost,
                });
            }
            observations
        });
        let mut operations = Vec::new();
        for (id, (a, b)) in [(2, 4), (0, 3), (1, 4)].into_iter().enumerate() {
            let call = tick();
            let mut repair = writer.begin(a, b, order, cleanup).unwrap();
            while repair.step().is_some() {
                std::thread::yield_now();
            }
            operations.push(Operation {
                id,
                kind: "swap",
                a,
                b,
                value: 0,
                call,
                response: tick(),
                cost: ReadCost::default(),
            });
        }
        operations.extend(first.join().unwrap());
        operations.extend(second.join().unwrap());
        operations
    });
    format!(
        "{{\"name\":\"threaded-{seed}-{order:?}-{cleanup:?}\",\"initial\":[1,2,4,8,15],\"operations\":[{}]}}",
        operations
            .iter()
            .map(Operation::json)
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn histories() {
    for order in [Order::TwoEnded, Order::Ordered] {
        for cleanup in [Cleanup::Lazy, Cleanup::Eager, Cleanup::Boundary] {
            for decoder in [Decoder::AllGroups, Decoder::Maximum, Decoder::Settled] {
                for seed in 1..=64 {
                    println!("{}", scheduled_history(seed, order, cleanup, decoder));
                }
            }
            for seed in 0..8 {
                println!("{}", threaded_history(seed, order, cleanup));
            }
        }
    }
}

fn costs() {
    println!("{{\"schema\":1,\"scope\":\"operation counts, no timing\",\"cases\":[");
    let mut separator = "";
    for n in [5, 17, 65, 257] {
        // Distinct exact identities, with XOR zero. Each aligned block of four
        // contributes zero; unlike an appended XOR this cannot duplicate a label.
        let mut labels = vec![1u16, 2, 4, 8, 15];
        for first in (16..16 + n - 5).step_by(4) {
            labels.extend((first..first + 4).map(|x| x as u16));
        }
        for order in [Order::TwoEnded, Order::Ordered] {
            for cleanup in [Cleanup::Lazy, Cleanup::Eager, Cleanup::Boundary] {
                let (mut writer, reader) = new::<0>(&labels);
                let mut expected = labels.clone();
                let mut rng = 731u64;
                let mut installs = 0;
                let mut absorbs = 0;
                let mut publications = 0;
                let mut update_loads = 0;
                let mut operand_loads = 0;
                let mut max_path_capacity = 0;
                let mut phase_loads = [0usize; 3];
                let mut raw_loads = 0;
                let mut reads = 0;
                for _ in 0..128 {
                    let a = random(&mut rng) as usize % n;
                    let b = random(&mut rng) as usize % n;
                    let cost = writer.swap(a, b, order, cleanup).unwrap();
                    expected.swap(a, b);
                    installs += cost.install_stores;
                    absorbs += cost.cleanup_stores;
                    publications += cost.publication_stores;
                    update_loads += cost.edge_update_loads;
                    operand_loads += cost.operand_loads;
                    max_path_capacity = max_path_capacity.max(cost.path_capacity_words);
                    for (v, &label) in expected.iter().enumerate() {
                        for (i, decoder) in [Decoder::AllGroups, Decoder::Maximum, Decoder::Settled]
                            .into_iter()
                            .enumerate()
                        {
                            let (value, cost) = reader.read(v, decoder);
                            assert_eq!(value, label);
                            assert_eq!(cost.retries, 0);
                            phase_loads[i] += cost.publication_loads;
                            raw_loads += cost.raw_loads;
                            reads += 1;
                            if cleanup == Cleanup::Boundary && decoder == Decoder::Settled {
                                assert_eq!(cost.publication_loads, 0);
                            }
                        }
                    }
                }
                print!(
                    "{separator}{{\"n\":{n},\"order\":\"{order:?}\",\"cleanup\":\"{cleanup:?}\",\"repairs_requested\":128,\"install_stores\":{installs},\"cleanup_stores\":{absorbs},\"publication_stores\":{publications},\"edge_update_loads\":{update_loads},\"operand_loads\":{operand_loads},\"reader_calls_all_decoders\":{reads},\"reader_raw_loads_all_decoders\":{raw_loads},\"publication_loads_by_decoder\":[{},{},{}],\"decoder_order\":[\"AllGroups\",\"Maximum\",\"Settled\"],\"path_capacity_peak_words\":{max_path_capacity},\"shared_atomic_payload_bytes\":{},\"reader_rmw\":0,\"writer_rmw\":0,\"retired_descriptors\":0}}",
                    phase_loads[0],
                    phase_loads[1],
                    phase_loads[2],
                    reader.shared_scalar_bytes()
                );
                separator = ",\n";
            }
        }
    }
    println!(
        "],\"fixed_stack_bytes\":{{\"writer\":{},\"reader\":{},\"repair\":{},\"read_attempt\":{}}},\"accounting_note\":\"atomic payload excludes Arc allocation/header/refcounts and Box metadata; type sizes include their inline handles; initialization and Arc clone/drop are outside query counts\"}}",
        size_of::<Writer<0>>(),
        size_of::<Reader<0>>(),
        size_of::<Repair<'_, 0>>(),
        size_of::<ReadAttempt<'_, 0>>()
    );
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("histories") => histories(),
        Some("costs") => costs(),
        _ => panic!("usage: residual-publication-research histories|costs"),
    }
}
