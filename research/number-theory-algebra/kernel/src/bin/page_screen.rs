//! Serialized bounded-page screening. See ../EXPERIMENT_PLAN.md for scope.
#![forbid(unsafe_code)]

use nazo_state_algebra_kernel::{
    AlgebraPage, GuardedAlgebraPage, HashbrownPage, Page, ResidueSwarPage, ScalarPage, SwarPage,
    TunedPage,
};
use std::hint::black_box;
use std::time::{Duration, Instant};

const ABSENT: u64 = 0x6b19_485d_f031_28ac;

#[derive(Clone, Copy)]
struct Entry {
    key: u64,
    hash: u64,
    value: u64,
}

#[derive(Clone, Copy)]
struct Query {
    page: usize,
    key: u64,
    hash: u64,
    expected: Option<u64>,
}

struct Config {
    backend: String,
    occupancy: usize,
    pages: usize,
    mode: String,
    seed: u64,
    read_ops: usize,
    rotate_ops: usize,
}

fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

impl Config {
    fn key(&self, id: usize) -> u64 {
        mix(self
            .seed
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            .wrapping_add(id as u64))
    }

    fn hash(&self, page: usize, key: u64) -> u64 {
        let raw = mix(key ^ 0x94e2_5b31_fa91_c8d7 ^ self.seed);
        match self.mode.as_str() {
            "uniform" => raw,
            "residue_collision" => (raw >> 8) * 251 + (mix(page as u64 ^ self.seed) % 251),
            _ => panic!("unknown hash mode"),
        }
    }

    fn row(
        &self,
        workload: &str,
        operations: usize,
        elapsed: Duration,
        checksum: u64,
        bytes: usize,
    ) {
        println!(
            "{},{},{},{},{},{},{},{},{},{},0,{}",
            self.backend,
            self.occupancy,
            self.pages,
            self.mode,
            self.seed,
            workload,
            operations,
            elapsed.as_nanos(),
            elapsed.as_nanos() as f64 / operations.max(1) as f64,
            checksum,
            bytes
        );
    }
}

fn preflight<P: Page<u64>>(pages: &[P], queries: &[Query]) {
    for query in queries {
        assert_eq!(
            pages[query.page].get(query.key, query.hash).copied(),
            query.expected
        );
    }
}

fn timed_reads<P: Page<u64>>(
    config: &Config,
    pages: &[P],
    queries: &[Query],
    name: &str,
    bytes: usize,
) {
    preflight(pages, queries);
    let mask = queries.len() - 1;
    let stride = ((mix(config.seed.wrapping_add(31)) as usize) | 1) & mask;
    // Every implementation gets the same warmup and supplied input stream.
    for i in 0..4096_usize {
        let q = queries[i.wrapping_mul(stride) & mask];
        black_box(pages[q.page].get(black_box(q.key), black_box(q.hash)));
    }
    let expected = (0..config.read_ops).fold(0_u64, |sum, i| {
        sum.wrapping_add(
            queries[i.wrapping_mul(stride) & mask]
                .expected
                .unwrap_or(ABSENT),
        )
    });
    let start = Instant::now();
    let mut checksum = 0_u64;
    for i in 0..config.read_ops {
        let q = queries[i.wrapping_mul(stride) & mask];
        let value = black_box(&pages[q.page]).get(black_box(q.key), black_box(q.hash));
        checksum = checksum.wrapping_add(value.copied().unwrap_or(ABSENT));
    }
    let elapsed = start.elapsed();
    assert_eq!(black_box(checksum), expected, "timed read digest");
    config.row(name, config.read_ops, elapsed, checksum, bytes);
}

fn run<P: Page<u64>>(config: Config) {
    let total = config.occupancy * config.pages;
    let stride = ((mix(config.seed.wrapping_add(7)) as usize) | 1) & (total - 1);
    let mut entries: Vec<Entry> = (0..total)
        .map(|id| {
            let key = config.key(id);
            Entry {
                key,
                hash: config.hash(id / config.occupancy, key),
                value: ((id + stride) & (total - 1)) as u64,
            }
        })
        .collect();

    let start = Instant::now();
    let mut pages: Vec<P> = (0..config.pages).map(|_| P::default()).collect();
    for (id, e) in entries.iter().enumerate() {
        assert_eq!(
            pages[id / config.occupancy].insert(e.key, e.hash, e.value),
            Ok(None)
        );
    }
    let construction = start.elapsed();
    let bytes = pages.iter().map(Page::resident_bytes).sum::<usize>()
        + (pages.capacity() - pages.len()) * std::mem::size_of::<P>();
    for p in &pages {
        assert_eq!(p.len(), config.occupancy);
        p.check_invariants().expect("constructed invariant");
    }
    config.row("construction", total, construction, 0, bytes);

    let hits: Vec<Query> = entries
        .iter()
        .enumerate()
        .map(|(id, e)| Query {
            page: id / config.occupancy,
            key: e.key,
            hash: e.hash,
            expected: Some(e.value),
        })
        .collect();
    let misses: Vec<Query> = (0..total)
        .map(|id| {
            let key = config.key(total + id);
            let page = id / config.occupancy;
            Query {
                page,
                key,
                hash: config.hash(page, key),
                expected: None,
            }
        })
        .collect();
    let mixed: Vec<Query> = hits
        .iter()
        .zip(&misses)
        .flat_map(|(a, b)| [*a, *b])
        .collect();
    timed_reads(&config, &pages, &hits, "hit", bytes);
    timed_reads(&config, &pages, &misses, "miss", bytes);
    timed_reads(&config, &pages, &mixed, "mixed", bytes);

    // The next query index comes from the actual returned stored value.
    let mut cursor = (config.seed as usize) & (total - 1);
    let mut expected_cursor = cursor;
    let mut expected_sum = 0_u64;
    for _ in 0..config.read_ops {
        expected_cursor = (expected_cursor + stride) & (total - 1);
        expected_sum = expected_sum.wrapping_add(expected_cursor as u64);
    }
    let mut checksum = 0_u64;
    let start = Instant::now();
    for _ in 0..config.read_ops {
        let q = hits[cursor];
        cursor = *black_box(&pages[q.page])
            .get(black_box(q.key), black_box(q.hash))
            .expect("dependent hit") as usize;
        checksum = checksum.wrapping_add(cursor as u64);
    }
    let elapsed = start.elapsed();
    assert_eq!(
        (black_box(cursor), black_box(checksum)),
        (expected_cursor, expected_sum)
    );
    config.row("dependent_hit", config.read_ops, elapsed, checksum, bytes);

    // Oracle trace generation is outside timing. Return checks are timed equally.
    let update_ops = config.read_ops.min(65_536);
    let mut updates = Vec::with_capacity(update_ops);
    for step in 0..update_ops {
        let id = step.wrapping_mul(stride) & (total - 1);
        let old = entries[id];
        let new = mix(old.value.wrapping_add(step as u64).wrapping_add(1));
        updates.push((id / config.occupancy, old, new));
        entries[id].value = new;
    }
    let start = Instant::now();
    checksum = 0;
    for &(page, old, new) in &updates {
        let returned = black_box(&mut pages[page]).insert(
            black_box(old.key),
            black_box(old.hash),
            black_box(new),
        );
        assert_eq!(returned, Ok(Some(old.value)), "overwrite return");
        checksum = checksum.wrapping_add(old.value);
    }
    let elapsed = start.elapsed();
    config.row("overwrite", update_ops, elapsed, checksum, bytes);

    for (id, e) in entries.iter().enumerate() {
        assert_eq!(
            pages[id / config.occupancy].get(e.key, e.hash).copied(),
            Some(e.value)
        );
    }
    preflight(&pages, &misses);
    drop(updates);

    let mut rotations = Vec::with_capacity(config.rotate_ops);
    for step in 0..config.rotate_ops {
        let id = step.wrapping_mul(stride) & (total - 1);
        let page = id / config.occupancy;
        let old = entries[id];
        let key = config.key(2 * total + step);
        let new = Entry {
            key,
            hash: config.hash(page, key),
            value: old.value,
        };
        rotations.push((page, old, new));
        entries[id] = new;
    }
    let start = Instant::now();
    checksum = 0;
    for &(page, old, new) in &rotations {
        let removed = black_box(&mut pages[page]).remove(black_box(old.key), black_box(old.hash));
        assert_eq!(removed, Some(old.value), "rotation removal");
        assert_eq!(
            black_box(&mut pages[page]).insert(
                black_box(new.key),
                black_box(new.hash),
                black_box(new.value)
            ),
            Ok(None)
        );
        checksum = checksum.wrapping_add(removed.unwrap());
    }
    let elapsed = start.elapsed();
    config.row("rotate", config.rotate_ops * 2, elapsed, checksum, bytes);

    // Independent final state from trace generation, not from candidate metadata.
    for (id, e) in entries.iter().enumerate() {
        assert_eq!(
            pages[id / config.occupancy].get(e.key, e.hash).copied(),
            Some(e.value)
        );
    }
    for p in &pages {
        assert_eq!(p.len(), config.occupancy);
        p.check_invariants().expect("final invariant");
    }
    for &(page, removed, _) in &rotations {
        assert_eq!(
            pages[page].get(removed.key, removed.hash),
            None,
            "removed key remains absent"
        );
    }
    preflight(&pages, &misses);
    drop(rotations);
    let final_bytes = pages.iter().map(Page::resident_bytes).sum::<usize>()
        + (pages.capacity() - pages.len()) * std::mem::size_of::<P>();
    let start = Instant::now();
    drop(pages);
    config.row("drop", total, start.elapsed(), 0, final_bytes);
}

fn main() {
    let status = std::fs::read_to_string("/proc/self/status").expect("Linux affinity evidence");
    let affinity = status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))
        .expect("Cpus_allowed_list")
        .trim();
    eprintln!("observed_affinity={affinity}");
    let args: Vec<String> = std::env::args().collect();
    assert_eq!(
        args.len(),
        8,
        "backend occupancy pages mode seed read_ops rotate_ops"
    );
    let config = Config {
        backend: args[1].clone(),
        occupancy: args[2].parse().unwrap(),
        pages: args[3].parse().unwrap(),
        mode: args[4].clone(),
        seed: args[5].parse().unwrap(),
        read_ops: args[6].parse().unwrap(),
        rotate_ops: args[7].parse().unwrap(),
    };
    assert!([1, 2, 4, 8].contains(&config.occupancy));
    assert!(config.pages.is_power_of_two());
    assert!(config.read_ops > 0 && config.rotate_ops > 0);
    println!(
        "backend,occupancy,pages,mode,seed,workload,operations,elapsed_ns,ns_per_op,checksum,errors,resident_bytes"
    );
    match config.backend.as_str() {
        "scalar" => run::<ScalarPage<u64>>(config),
        "swar" => run::<SwarPage<u64>>(config),
        "residue_swar" => run::<ResidueSwarPage<u64>>(config),
        "hashbrown" => run::<HashbrownPage<u64>>(config),
        "polynomial" => run::<AlgebraPage<u64>>(config),
        "guarded_polynomial" => run::<GuardedAlgebraPage<u64>>(config),
        "selected_polynomial" => run::<TunedPage<u64>>(config),
        _ => panic!("unknown backend"),
    }
}
