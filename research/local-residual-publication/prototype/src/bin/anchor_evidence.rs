#![forbid(unsafe_code)]
//! Actual anchor-prototype histories/counts; not a hardware speed benchmark.

use residual_publication_research::{Order, anchor::*};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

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
                cost_json(self.cost)
            )
        }
    }
}

fn cost_json(c: ReadCost) -> String {
    format!(
        "{{\"raw\":{},\"hint\":{},\"descriptor\":{},\"anchor\":{},\"publication\":0,\"rmw\":{},\"retries\":{},\"attempts\":{}}}",
        c.raw_loads, c.hint_loads, c.descriptor_loads, c.anchor_loads, c.rmw, c.retries, c.attempts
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
    fn step(&mut self, time: &mut usize, operations: &mut Vec<Operation>) {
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

fn scheduled(seed: u64, order: Order) -> String {
    let (mut writer, reader) = new::<0>(&[1, 2, 4, 8, 15]);
    let (mut rng, mut time, mut operations) = (seed.max(1), 0, Vec::new());
    let mut slots = [
        ReadSlot {
            reader: &reader,
            attempt: None,
            vertex: seed as usize % 5,
            id: 10,
            call: 0,
            done: false,
        },
        ReadSlot {
            reader: &reader,
            attempt: None,
            vertex: (seed as usize + 2) % 5,
            id: 11,
            call: 0,
            done: false,
        },
    ];
    slots[0].step(&mut time, &mut operations);
    slots[0].step(&mut time, &mut operations);
    for (id, (s, t)) in [(2, 4), (0, 3), (1, 4)].into_iter().enumerate() {
        time += 1;
        let call = time;
        let mut repair = writer.begin(s, t, order).unwrap();
        let mut microsteps = 0;
        loop {
            microsteps += 1;
            assert!(microsteps < 1000, "finite scheduler failed to advance");
            match random(&mut rng) % 3 {
                0 if !(seed.is_multiple_of(4) && id < 2) => {
                    slots[0].step(&mut time, &mut operations)
                }
                1 => slots[1].step(&mut time, &mut operations),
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
            a: s,
            b: t,
            value: 0,
            call,
            response: time,
            cost: ReadCost::default(),
        });
    }
    for slot in &mut slots {
        while !slot.done {
            slot.step(&mut time, &mut operations);
        }
    }
    format!(
        "{{\"name\":\"anchor-scheduled-{seed}-{order:?}\",\"initial\":[1,2,4,8,15],\"operations\":[{}]}}",
        operations
            .iter()
            .map(Operation::json)
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn threaded(seed: usize, order: Order) -> String {
    let (mut writer, reader) = new::<0>(&[1, 2, 4, 8, 15]);
    // This clock is instrumentation, not part of the algorithm or a timing claim.
    let clock = AtomicU64::new(0);
    let tick = || clock.fetch_add(1, SeqCst) as usize;
    let operations = std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            let mut found = Vec::new();
            for (id, v) in [(10, seed % 5), (11, (seed + 1) % 5)] {
                let call = tick();
                std::thread::yield_now();
                let (value, cost) = reader.read(v);
                found.push(Operation {
                    id,
                    kind: "read",
                    a: v,
                    b: 0,
                    value,
                    call,
                    response: tick(),
                    cost,
                });
            }
            found
        });
        let second = scope.spawn(|| {
            let mut found = Vec::new();
            for (id, v) in [(12, (seed + 2) % 5), (13, (seed + 3) % 5)] {
                let call = tick();
                std::thread::yield_now();
                let (value, cost) = reader.read(v);
                found.push(Operation {
                    id,
                    kind: "read",
                    a: v,
                    b: 0,
                    value,
                    call,
                    response: tick(),
                    cost,
                });
            }
            found
        });
        let mut operations = Vec::new();
        for (id, (s, t)) in [(2, 4), (0, 3), (1, 4)].into_iter().enumerate() {
            let call = tick();
            let mut repair = writer.begin(s, t, order).unwrap();
            while repair.step().is_some() {
                std::thread::yield_now();
            }
            operations.push(Operation {
                id,
                kind: "swap",
                a: s,
                b: t,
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
        "{{\"name\":\"anchor-threaded-{seed}-{order:?}\",\"initial\":[1,2,4,8,15],\"operations\":[{}]}}",
        operations
            .iter()
            .map(Operation::json)
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn histories() {
    for order in [Order::TwoEnded, Order::Ordered] {
        for seed in 1..=64 {
            println!("{}", scheduled(seed, order));
        }
        for seed in 0..8 {
            println!("{}", threaded(seed, order));
        }
    }
}

fn unique_zero_sum_labels(n: usize) -> Vec<u16> {
    let mut labels = vec![1, 2, 4, 8, 15];
    let mut first = 16u16;
    while labels.len() < n {
        labels.extend(first..first + 4);
        first += 4;
    }
    assert_eq!(labels.len(), n);
    assert_eq!(labels.iter().fold(0, |a, &b| a ^ b), 0);
    labels
}

fn costs() {
    println!(
        "{{\"schema\":1,\"scope\":\"operation counts, no timing\",\"generation_bits\":16,\"maximum_modifying_generations\":65535,\"cases\":["
    );
    let mut separator = "";
    for n in [5, 17, 65, 257] {
        let labels = unique_zero_sum_labels(n);
        for order in [Order::TwoEnded, Order::Ordered] {
            let (mut writer, reader) = new::<0>(&labels);
            let mut expected = labels.clone();
            let mut rng = 731u64;
            let (mut pre, mut commits, mut settlements, mut operands, mut updates) =
                (0, 0, 0, 0, 0);
            let (mut preflight, mut max_capacity, mut raw, mut anchors, mut reads) =
                (0, 0, 0, 0, 0);
            for _ in 0..128 {
                let s = random(&mut rng) as usize % n;
                let t = random(&mut rng) as usize % n;
                let cost = writer.swap(s, t, order).unwrap();
                expected.swap(s, t);
                let length = cost.precommit_stores + cost.anchor_commit_stores;
                assert_eq!(cost.route_preflight_steps, length);
                assert_eq!(cost.settlement_stores, usize::from(length > 1));
                assert_eq!(cost.anchor_commit_stores, usize::from(s != t));
                pre += cost.precommit_stores;
                commits += cost.anchor_commit_stores;
                settlements += cost.settlement_stores;
                operands += cost.operand_loads;
                updates += cost.edge_update_loads;
                preflight += cost.route_preflight_steps;
                max_capacity = max_capacity.max(cost.path_capacity_words);
                for (v, &label) in expected.iter().enumerate() {
                    let (actual, cost) = reader.read(v);
                    assert_eq!(actual, label);
                    assert_eq!(cost.anchor_loads + cost.retries + cost.rmw, 0);
                    raw += cost.raw_loads;
                    anchors += cost.anchor_loads;
                    reads += 1;
                }
            }
            print!(
                "{separator}{{\"n\":{n},\"order\":\"{order:?}\",\"repairs_requested\":128,\"precommit_edge_stores\":{pre},\"anchor_commit_edge_stores\":{commits},\"settlement_edge_stores\":{settlements},\"total_edge_stores\":{},\"separate_publication_stores\":0,\"operand_loads\":{operands},\"edge_update_loads\":{updates},\"preflight_route_steps\":{preflight},\"reader_calls\":{reads},\"reader_raw_loads\":{raw},\"reader_additional_anchor_loads\":{anchors},\"path_capacity_peak_words\":{max_capacity},\"shared_atomic_payload_bytes\":{},\"reader_rmw\":0,\"writer_rmw\":0,\"retired_descriptors\":0}}",
                pre + commits + settlements,
                reader.shared_scalar_bytes()
            );
            separator = ",\n";
        }
    }
    println!(
        "],\"fixed_stack_bytes\":{{\"writer\":{},\"reader\":{},\"repair\":{},\"read_attempt\":{}}},\"accounting_note\":\"atomic payload excludes Arc allocation/header/refcounts and Box metadata; inline type sizes include handles; query cost excludes Arc clone/drop; initial handles are distinct with zero XOR; no hardware latency measured\"}}",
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
        _ => panic!("usage: anchor_evidence histories|costs"),
    }
}
