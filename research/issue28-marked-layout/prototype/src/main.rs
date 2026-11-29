use issue28_marked_layout::{Layout, Record, Work};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::rc::Rc;

// Deliberately not Clone. Exact native address and destructor count are
// checked independently of the integer layout and the path cost counter.
struct Payload {
    identity: usize,
    bytes: [u8; 32],
    drops: Rc<Cell<usize>>,
}

impl Drop for Payload {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

type NativeLayout = Layout<Vec<u8>, Payload>;

fn key(id: usize) -> Vec<u8> {
    let mut k = b"same-prefix/full-key/".to_vec();
    k.extend_from_slice(&id.to_le_bytes());
    k.extend_from_slice(b"/not-a-fingerprint");
    k
}

fn native(id: usize, kind: usize, drops: &Rc<Cell<usize>>) -> Box<Record<Vec<u8>, Payload>> {
    Box::new(Record {
        key: key(id),
        kind,
        value: Payload {
            identity: id,
            bytes: [id as u8; 32],
            drops: drops.clone(),
        },
    })
}

// This is a verifier snapshot, not runtime metadata or part of finder cost.
#[derive(PartialEq, Eq, Debug)]
struct Identity {
    block: usize,
    kind: usize,
    address: usize,
    payload: usize,
    bytes: [u8; 32],
}

fn snapshot(layout: &NativeLayout) -> BTreeMap<Vec<u8>, Identity> {
    layout
        .records()
        .map(|(block, r)| {
            (
                r.key.clone(),
                Identity {
                    block,
                    kind: r.kind,
                    address: &r.value as *const Payload as usize,
                    payload: r.value.identity,
                    bytes: r.value.bytes,
                },
            )
        })
        .collect()
}

fn check_survivors(
    before: &BTreeMap<Vec<u8>, Identity>,
    after: &BTreeMap<Vec<u8>, Identity>,
) -> usize {
    let mut moved = 0;
    for (key, old) in before {
        let new = after.get(key).expect("full key survives");
        assert_eq!(old.address, new.address, "native payload address changed");
        assert_eq!(old.payload, new.payload);
        assert_eq!(old.bytes, new.bytes);
        moved += usize::from(old.block != new.block);
    }
    moved
}

fn numbers(s: &str) -> Vec<usize> {
    s.split(',')
        .map(|x| x.parse().expect("integer list"))
        .collect()
}

#[derive(Default)]
struct Totals {
    cases: usize,
    admitted: usize,
    infeasible: usize,
    max_moves: usize,
    max_blocks: usize,
    max_mask_tests: usize,
    max_bucket_reads: usize,
    max_candidate_reads: usize,
    max_key_slots: usize,
}

fn verify_corpus(file: &str) -> Totals {
    let mut totals = Totals::default();
    let input = fs::read_to_string(file).expect("independent TSV oracle");
    for (line_no, line) in input.lines().enumerate() {
        if line.starts_with("q\t") || line.starts_with('#') || line.is_empty() {
            continue;
        }
        let columns: Vec<_> = line.split('\t').collect();
        assert_eq!(columns.len(), 8, "TSV schema at line {}", line_no + 1);
        let q: usize = columns[0].parse().unwrap();
        let n: usize = columns[1].parse().unwrap();
        let operation = columns[2];
        let anchor: isize = columns[3].parse().unwrap();
        let kind: isize = columns[4].parse().unwrap();
        let masks = numbers(columns[5]);
        let capacities = numbers(columns[6]);
        let expected: isize = columns[7].parse().unwrap();
        assert_eq!(masks.len(), n);
        assert_eq!(capacities.len(), n);
        let drops = Rc::new(Cell::new(0));
        let mut layout = NativeLayout::new(q, &capacities);
        let mut created = 0;
        for (i, mask) in masks.iter().enumerate() {
            for t in 0..q {
                if mask & (1 << t) != 0 {
                    layout.place_initial(i, native(i * q + t, t, &drops));
                    created += 1;
                }
            }
        }
        layout.validate();
        let before = snapshot(&layout);
        let result = match operation {
            "grow" | "insert" => {
                created += 1;
                let record = native(n * q, kind as usize, &drops);
                let grow = (operation == "grow").then_some(anchor as usize);
                match layout.insert(record, grow) {
                    Ok(work) => Some(work),
                    Err(record) => {
                        drop(record);
                        None
                    }
                }
            }
            "shrink" => layout.shrink(anchor as usize),
            "retag" => layout.change_kind(&key(anchor as usize), kind as usize),
            _ => panic!("unknown operation {operation}"),
        };
        layout.validate();
        let after = snapshot(&layout);
        assert_eq!(
            result.is_some(),
            expected >= 0,
            "admission mismatch at line {}: {line}",
            line_no + 1
        );
        if let Some(work) = result {
            let measured = check_survivors(&before, &after);
            assert_eq!(
                measured,
                expected as usize,
                "minimum moves at line {}: {line}",
                line_no + 1
            );
            assert_eq!(measured, work.old_record_moves);
            let mut wanted_capacities = capacities.clone();
            if operation == "grow" {
                wanted_capacities[anchor as usize] += 1;
            }
            if operation == "shrink" {
                wanted_capacities[anchor as usize] -= 1;
            }
            assert_eq!(layout.capacities(), wanted_capacities);
            let inserted = matches!(operation, "insert" | "grow");
            assert_eq!(after.len(), before.len() + usize::from(inserted));
            for (old_key, old) in &before {
                let expected_kind = if operation == "retag" && *old_key == key(anchor as usize) {
                    kind as usize
                } else {
                    old.kind
                };
                assert_eq!(
                    after[old_key].kind, expected_kind,
                    "only the named key changes class"
                );
            }
            if inserted {
                let fresh = after.get(&key(n * q)).expect("fresh exact key");
                assert_eq!(fresh.payload, n * q);
                assert_eq!(fresh.kind, kind as usize);
            }
            let bound = if operation == "shrink" { q + 1 } else { q };
            assert!(
                work.changed_blocks <= bound,
                "block support at line {}",
                line_no + 1
            );
            totals.admitted += 1;
            totals.max_moves = totals.max_moves.max(measured);
            totals.max_blocks = totals.max_blocks.max(work.changed_blocks);
            totals.max_mask_tests = totals.max_mask_tests.max(work.mask_tests);
            totals.max_bucket_reads = totals.max_bucket_reads.max(work.bucket_reads);
            totals.max_candidate_reads = totals.max_candidate_reads.max(work.candidate_reads);
            totals.max_key_slots = totals.max_key_slots.max(work.key_slot_probes);
        } else {
            assert_eq!(before, after, "rejected operation changed native state");
            assert_eq!(layout.capacities(), capacities);
            totals.infeasible += 1;
        }
        drop(layout);
        assert_eq!(drops.get(), created, "each native payload drops once");
        totals.cases += 1;
    }
    totals
}

fn verify_named_lifecycle() -> usize {
    let drops = Rc::new(Cell::new(0));
    let mut layout = NativeLayout::new(3, &[1, 1, 2]);
    layout.place_initial(0, native(0, 0, &drops));
    layout.place_initial(1, native(1, 1, &drops));
    layout.place_initial(2, native(2, 0, &drops));
    let before = snapshot(&layout);
    let shrink = layout.shrink(0).expect("two-record evacuation");
    assert_eq!(shrink.old_record_moves, 2);
    assert_eq!(shrink.changed_blocks, 3);
    assert_eq!(check_survivors(&before, &snapshot(&layout)), 2);
    layout.validate();
    let mut accepted = 1;
    // Sustained transitions, not a collection of fresh-state-only checks.
    for round in 0..200 {
        let id = round % 3;
        let before = snapshot(&layout);
        let old_capacities = layout.capacities();
        if let Some(work) = layout.change_kind(&key(id), (round / 3) % 3) {
            assert_eq!(
                check_survivors(&before, &snapshot(&layout)),
                work.old_record_moves
            );
            assert!(work.changed_blocks <= 3);
            accepted += 1;
        } else {
            assert_eq!(before, snapshot(&layout));
        }
        assert_eq!(old_capacities, layout.capacities());
        layout.validate();
        for expected in 0..3 {
            let value = layout
                .get(&key(expected))
                .expect("borrow exact native value");
            assert_eq!(value.identity, expected);
        }
    }
    let duplicate = native(0, 2, &drops);
    let duplicate = match layout.insert(duplicate, None) {
        Err(record) => record,
        Ok(_) => panic!("duplicate full key accepted"),
    };
    drop(duplicate);
    assert_eq!(drops.get(), 1);
    for id in 0..3 {
        let address = snapshot(&layout)[&key(id)].address;
        let (record, work) = layout.remove(&key(id)).expect("named remove");
        assert_eq!(&record.value as *const Payload as usize, address);
        assert_eq!(record.key, key(id));
        assert_eq!(record.value.identity, id);
        assert_eq!(work.old_record_moves, 0);
        assert!(layout.get(&key(id)).is_none());
        drop(record);
        layout.validate();
        accepted += 1;
    }
    let n = layout.append_empty(3);
    assert_eq!(n, 3);
    layout.validate();
    drop(layout);
    assert_eq!(drops.get(), 4);
    accepted
}

fn sharp_family(q: usize, padding: usize) -> (Work, usize) {
    let drops = Rc::new(Cell::new(0));
    let mut capacities = vec![q - 1];
    capacities.extend(1..q);
    capacities.extend(std::iter::repeat_n(0, padding));
    let mut layout = NativeLayout::new(q, &capacities);
    let mut created = 0;
    for t in 0..q - 1 {
        layout.place_initial(0, native(created, t, &drops));
        created += 1;
    }
    for k in 1..q {
        for t in 0..k - 1 {
            layout.place_initial(k, native(created, t, &drops));
            created += 1;
        }
        layout.place_initial(k, native(created, k, &drops));
        created += 1;
    }
    let before = snapshot(&layout);
    let bytes = layout.index_bytes();
    let work = match layout.insert(native(created, 0, &drops), Some(0)) {
        Ok(work) => work,
        Err(_) => panic!("sharp-family request rejected"),
    };
    assert_eq!(work.old_record_moves, q - 1);
    assert_eq!(work.changed_blocks, q);
    assert_eq!(check_survivors(&before, &snapshot(&layout)), q - 1);
    layout.validate();
    drop(layout);
    assert_eq!(drops.get(), created + 1);
    (work, bytes)
}

fn main() {
    let path = env::args()
        .nth(1)
        .expect("usage: issue28-marked-layout ORACLE.tsv");
    let totals = verify_corpus(&path);
    let lifecycle = verify_named_lifecycle();
    let mut sharp = Vec::new();
    for q in 1..=8 {
        let (work, bytes) = sharp_family(q, 0);
        sharp.push(format!(
            "{{\"q\":{q},\"old_moves\":{},\"blocks\":{},\"index_buffer_bytes\":{bytes}}}",
            work.old_record_moves, work.changed_blocks
        ));
    }
    let mut scaling = Vec::new();
    let mut baseline = None;
    for n in [3, 16, 256, 4096] {
        let (w, bytes) = sharp_family(3, n - 3);
        let signature = (
            w.mask_tests,
            w.bucket_reads,
            w.candidate_reads,
            w.index_relinks,
        );
        if let Some(previous) = baseline {
            assert_eq!(signature, previous);
        }
        baseline = Some(signature);
        scaling.push(format!("{{\"N\":{n},\"mask_tests\":{},\"bucket_reads\":{},\"candidate_reads\":{},\"index_relinks\":{},\"key_slot_probes\":{},\"index_buffer_bytes\":{bytes}}}", w.mask_tests,w.bucket_reads,w.candidate_reads,w.index_relinks,w.key_slot_probes));
    }
    println!(
        "{{\n  \"status\":\"passed\",\n  \"oracle_cases\":{},\n  \"admitted\":{},\n  \"infeasible\":{},\n  \"max_old_moves\":{},\n  \"max_changed_blocks\":{},\n  \"max_mask_tests\":{},\n  \"max_bucket_reads\":{},\n  \"max_candidate_reads\":{},\n  \"max_key_slot_probes\":{},\n  \"named_lifecycle_accepted\":{lifecycle},\n  \"sharp_family\":[{}],\n  \"operation_count_scaling\":[{}],\n  \"scope\":\"Sequential exact-identity prototype; operation counts, not timings; full-key lookup and initialization separately charged; no concurrent or durable publication\"\n}}",
        totals.cases,
        totals.admitted,
        totals.infeasible,
        totals.max_moves,
        totals.max_blocks,
        totals.max_mask_tests,
        totals.max_bucket_reads,
        totals.max_candidate_reads,
        totals.max_key_slots,
        sharp.join(","),
        scaling.join(",")
    );
}
