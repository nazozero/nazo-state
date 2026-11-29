//! Proof-level 24-owner / three-future-bit physical family.
//! This bounded local fixture is not a global dictionary or a timed engine.
//! Encode/decode uses only Box addresses, never fields of the native objects.
//! Tags travel with owners and are not used to hide additional information.
use std::collections::BTreeMap;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

const M: usize = 24;
const BITS: usize = 3;
const BASE32_ONES: u64 =
    1 | (1 << 5) | (1 << 10) | (1 << 15) | (1 << 20) | (1 << 25) | (1 << 30) | (1 << 35);

fn class_range(counts: u64, class: usize) -> (usize, usize) {
    let prefixes = counts.wrapping_mul(BASE32_ONES);
    let start = if class == 0 {
        0
    } else {
        ((prefixes >> (5 * (class - 1))) & 31) as usize
    };
    let end = ((prefixes >> (5 * class)) & 31) as usize;
    (start, end)
}

fn class_lane_mask(counts: u64, class: usize) -> u64 {
    let (start, end) = class_range(counts, class);
    ((1_u64 << (2 * end)) - 1) ^ ((1_u64 << (2 * start)) - 1)
}

fn verify_prefix_counts() -> usize {
    let mut rng = 0xa409_3822_299f_31d0;
    for occupied_class in 0..8 {
        let packed = 24_u64 << (5 * occupied_class);
        for class in 0..8 {
            let start = if class <= occupied_class { 0 } else { 24 };
            let end = if class < occupied_class { 0 } else { 24 };
            assert_eq!(class_range(packed, class), (start, end));
        }
    }
    for step in 0..100_000 {
        let mut fields = [0_usize; 8];
        let population = if step < 25 {
            step
        } else {
            random(&mut rng) as usize % 25
        };
        for _ in 0..population {
            fields[(random(&mut rng) & 7) as usize] += 1;
        }
        let packed = fields
            .iter()
            .enumerate()
            .fold(0_u64, |word, (class, &count)| {
                word | ((count as u64) << (5 * class))
            });
        let mut start = 0;
        for (class, &count) in fields.iter().enumerate() {
            let end = start + count;
            assert_eq!(class_range(packed, class), (start, end));
            let expected = (start..end).fold(0_u64, |mask, slot| mask | (3 << (2 * slot)));
            assert_eq!(class_lane_mask(packed, class), expected);
            start = end;
        }
        assert_eq!(start, population);
    }
    100_008
}

fn falling(m: usize, n: usize) -> u128 {
    (0..n).fold(1, |p, i| p * (m - i) as u128)
}

fn rank(m: usize, positions: &[usize]) -> u128 {
    let mut used = 0_u32;
    let mut result = 0_u128;
    for (j, &position) in positions.iter().enumerate() {
        assert!(position < m && used & (1 << position) == 0);
        let lower = (1_u32 << position) - 1;
        let digit = (lower & !used).count_ones();
        result = result * (m - j) as u128 + u128::from(digit);
        used |= 1 << position;
    }
    result
}

fn unrank(m: usize, n: usize, mut number: u128) -> [usize; M] {
    assert!(m <= M && n <= m && number < falling(m, n));
    let mut digits = [0_usize; M];
    for j in (0..n).rev() {
        digits[j] = (number % (m - j) as u128) as usize;
        number /= (m - j) as u128;
    }
    assert_eq!(number, 0);
    let mut free = (1_u32 << m) - 1;
    let mut positions = [0; M];
    for j in 0..n {
        let mut choices = free;
        for _ in 0..digits[j] {
            choices &= choices - 1;
        }
        let position = choices.trailing_zeros() as usize;
        positions[j] = position;
        free &= !(1 << position);
    }
    positions
}

#[derive(Default, Debug, Clone, Copy)]
struct Work {
    changed_survivors: usize,
    survivor_transfers: usize,
    cycles: usize,
}

struct Image {
    addresses: [usize; M],
    positions: [usize; M],
    len: usize,
    message: u128,
}

// Owners occupy the first three aligned 64-byte regions on a 64-bit target;
// the 48 tag bytes occupy the fourth. The last sixteen bytes are padding in
// this bounded fixture; an integrated map's overflow owner consumes eight.
#[repr(C, align(64))]
struct Window<T> {
    owners: [Option<Box<T>>; M],
    tags: [u16; M],
}

impl<T> Window<T> {
    fn new() -> Self {
        Self {
            owners: std::array::from_fn(|_| None),
            tags: [0; M],
        }
    }

    fn image(&self) -> Image {
        let mut labels = [(0_usize, 0_usize); M];
        let mut len = 0;
        for (position, owner) in self.owners.iter().enumerate() {
            if let Some(owner) = owner {
                labels[len] = (std::ptr::from_ref(owner.as_ref()).addr(), position);
                len += 1;
                assert_ne!(self.tags[position], 0);
            } else {
                assert_eq!(self.tags[position], 0);
            }
        }
        labels[..len].sort_unstable();
        let addresses = std::array::from_fn(|j| labels[j].0);
        let positions = std::array::from_fn(|j| labels[j].1);
        let message = rank(M, &positions[..len]);
        assert!(
            message < (1_u128 << (BITS * len)),
            "outside canonical family"
        );
        Image {
            addresses,
            positions,
            len,
            message,
        }
    }

    fn transfer(&mut self, source: usize, destination: usize) {
        assert!(self.owners[destination].is_none());
        self.owners[destination] = Some(self.owners[source].take().unwrap());
        self.tags[destination] = self.tags[source];
        self.tags[source] = 0;
    }

    fn execute(&mut self, mut destinations: [Option<usize>; M]) -> Work {
        let mut work = Work {
            changed_survivors: destinations.iter().flatten().count(),
            ..Work::default()
        };
        while let Some(source) = destinations.iter().position(Option::is_some) {
            if let Some((from, to)) = destinations.iter().enumerate().find_map(|(from, to)| {
                to.filter(|&to| self.owners[to].is_none())
                    .map(|to| (from, to))
            }) {
                self.transfer(from, to);
                destinations[from] = None;
                work.survivor_transfers += 1;
                continue;
            }
            // The remaining components are cycles. Exactly one native owner
            // and its tag are staged; no payload is cloned or dereferenced.
            let final_hole = destinations[source].take().unwrap();
            let temporary = self.owners[source].take().unwrap();
            let temporary_tag = self.tags[source];
            self.tags[source] = 0;
            work.cycles += 1;
            work.survivor_transfers += 1; // source -> temporary
            let mut hole = source;
            while hole != final_hole {
                let predecessor = destinations
                    .iter()
                    .position(|&to| to == Some(hole))
                    .unwrap();
                self.transfer(predecessor, hole);
                destinations[predecessor] = None;
                work.survivor_transfers += 1;
                hole = predecessor;
            }
            assert!(self.owners[final_hole].is_none());
            self.owners[final_hole] = Some(temporary);
            self.tags[final_hole] = temporary_tag;
            work.survivor_transfers += 1; // temporary -> final position
        }
        assert_eq!(
            work.survivor_transfers,
            work.changed_survivors + work.cycles
        );
        work
    }

    fn insert(&mut self, owner: Box<T>, tag: u16, future: u8) -> Work {
        assert!(tag != 0 && future < 8);
        let old = self.image();
        assert!(old.len < M);
        let address = std::ptr::from_ref(owner.as_ref()).addr();
        let new_rank = old.addresses[..old.len].partition_point(|&a| a < address);
        let mut message = 0_u128;
        for j in 0..=old.len {
            let bits = if j == new_rank {
                u128::from(future)
            } else {
                let old_rank = if j < new_rank { j } else { j - 1 };
                (old.message >> (BITS * old_rank)) & 7
            };
            message |= bits << (BITS * j);
        }
        let target = unrank(M, old.len + 1, message);
        let mut destinations = [None; M];
        for j in 0..old.len {
            let next_rank = j + usize::from(j >= new_rank);
            if old.positions[j] != target[next_rank] {
                destinations[old.positions[j]] = Some(target[next_rank]);
            }
        }
        let work = self.execute(destinations);
        let slot = target[new_rank];
        assert!(self.owners[slot].is_none());
        self.owners[slot] = Some(owner);
        self.tags[slot] = tag;
        assert!(work.changed_survivors <= M - 1);
        work
    }

    fn remove(&mut self, slot: usize) -> (Box<T>, Work) {
        let old = self.image();
        let removed_rank = old.positions[..old.len]
            .iter()
            .position(|&s| s == slot)
            .unwrap();
        let mut message = 0_u128;
        let mut j = 0;
        for previous in 0..old.len {
            if previous == removed_rank {
                continue;
            }
            message |= ((old.message >> (BITS * previous)) & 7) << (BITS * j);
            j += 1;
        }
        let target = unrank(M, old.len - 1, message);
        let mut destinations = [None; M];
        for previous in 0..old.len {
            if previous == removed_rank {
                continue;
            }
            let next_rank = previous - usize::from(previous > removed_rank);
            if old.positions[previous] != target[next_rank] {
                destinations[old.positions[previous]] = Some(target[next_rank]);
            }
        }
        let owner = self.owners[slot].take().unwrap();
        self.tags[slot] = 0;
        let work = self.execute(destinations);
        assert!(work.changed_survivors <= M - 1);
        (owner, work)
    }
}

/// Strong same-line control: physical class grouping plus forty explicit bits.
/// The unused overflow head reserves the same eight bytes as a complete tile.
#[repr(C, align(64))]
struct Grouped<T> {
    owners: [Option<Box<T>>; M],
    tags: [u16; M],
    counts: u64,
    overflow_head: Option<Box<T>>,
}

impl<T> Grouped<T> {
    fn new() -> Self {
        Self {
            owners: std::array::from_fn(|_| None),
            tags: [0; M],
            counts: 0,
            overflow_head: None,
        }
    }

    fn count(&self, class: usize) -> usize {
        ((self.counts >> (5 * class)) & 31) as usize
    }

    fn boundaries(&self) -> [usize; 9] {
        let mut starts = [0; 9];
        for class in 0..8 {
            starts[class + 1] = starts[class] + self.count(class);
        }
        starts
    }

    fn transfer(&mut self, source: usize, destination: usize) {
        assert!(self.owners[destination].is_none());
        self.owners[destination] = Some(self.owners[source].take().unwrap());
        self.tags[destination] = self.tags[source];
        self.tags[source] = 0;
    }

    fn insert(&mut self, owner: Box<T>, tag: u16, future: u8) -> Work {
        assert!(tag != 0 && future < 8);
        let class = usize::from(future);
        let starts = self.boundaries();
        assert!(starts[8] < M);
        let mut hole = starts[8];
        let mut work = Work::default();
        for next in (class + 1..8).rev() {
            if starts[next] != starts[next + 1] {
                // Shift this whole class one slot right by transferring only
                // its first owner to the vacancy at its old right boundary.
                self.transfer(starts[next], hole);
                hole = starts[next];
                work.changed_survivors += 1;
            }
        }
        assert_eq!(hole, starts[class + 1]);
        self.owners[hole] = Some(owner);
        self.tags[hole] = tag;
        self.counts += 1_u64 << (5 * class);
        work.survivor_transfers = work.changed_survivors;
        assert!(work.changed_survivors <= 7);
        work
    }

    fn remove(&mut self, slot: usize) -> (Box<T>, Work) {
        let starts = self.boundaries();
        assert!(slot < starts[8]);
        let class = (0..8).find(|&class| slot < starts[class + 1]).unwrap();
        let owner = self.owners[slot].take().unwrap();
        self.tags[slot] = 0;
        let mut hole = slot;
        let mut work = Work::default();
        let own_tail = starts[class + 1] - 1;
        if hole != own_tail {
            self.transfer(own_tail, hole);
            hole = own_tail;
            work.changed_survivors += 1;
        }
        for next in class + 1..8 {
            if starts[next] != starts[next + 1] {
                // Shift this whole class one slot left by transferring only
                // its last owner into the vacancy at its old left boundary.
                let tail = starts[next + 1] - 1;
                self.transfer(tail, hole);
                hole = tail;
                work.changed_survivors += 1;
            }
        }
        assert_eq!(hole, starts[8] - 1);
        self.counts -= 1_u64 << (5 * class);
        work.survivor_transfers = work.changed_survivors;
        assert!(work.changed_survivors <= 8);
        (owner, work)
    }

    fn logical(&self) -> BTreeMap<usize, (u8, u16)> {
        let starts = self.boundaries();
        assert_eq!(self.counts >> 40, 0);
        let mut result = BTreeMap::new();
        for class in 0..8 {
            for slot in starts[class]..starts[class + 1] {
                let owner = self.owners[slot].as_ref().unwrap();
                let address = std::ptr::from_ref(owner.as_ref()).addr();
                assert!(
                    result
                        .insert(address, (class as u8, self.tags[slot]))
                        .is_none()
                );
            }
        }
        for slot in starts[8]..M {
            assert!(self.owners[slot].is_none());
            assert_eq!(self.tags[slot], 0);
        }
        result
    }
}

fn verify_grouped() -> (usize, usize, usize, usize) {
    let drop_count = Arc::new(AtomicUsize::new(0));
    let mut table = Grouped::new();
    let mut expected = BTreeMap::new();
    let mut rng = 0x1319_8a2e_0370_7344;
    let mut made = 0;
    let mut max_insert = 0;
    let mut max_delete = 0;
    let mut transfers = 0;
    for step in 0..20_000_u64 {
        let input = random(&mut rng);
        let work = if expected.is_empty() || (expected.len() < M && input & 3 != 0) {
            let owner = Box::new(Native {
                serial: step,
                drop_count: drop_count.clone(),
            });
            let address = std::ptr::from_ref(owner.as_ref()).addr();
            let future = ((input >> 17) & 7) as u8;
            let work = table.insert(owner, 0x8001, future);
            expected.insert(address, (future, 0x8001));
            made += 1;
            max_insert = max_insert.max(work.changed_survivors);
            work
        } else {
            let address = *expected
                .keys()
                .nth(input as usize % expected.len())
                .unwrap();
            let slot = table
                .owners
                .iter()
                .position(|o| {
                    o.as_ref()
                        .is_some_and(|o| std::ptr::from_ref(o.as_ref()).addr() == address)
                })
                .unwrap();
            let (owner, work) = table.remove(slot);
            assert_eq!(std::ptr::from_ref(owner.as_ref()).addr(), address);
            expected.remove(&address);
            drop(owner);
            max_delete = max_delete.max(work.changed_survivors);
            work
        };
        transfers += work.survivor_transfers;
        assert_eq!(work.cycles, 0);
        assert_eq!(table.logical(), expected);
        assert_eq!(drop_count.load(Ordering::Relaxed), made - expected.len());
    }
    drop(table);
    assert_eq!(drop_count.load(Ordering::Relaxed), made);
    assert_eq!(std::mem::size_of::<Grouped<Native>>(), 256);
    assert_eq!(std::mem::offset_of!(Grouped<Native>, tags), 192);
    assert_eq!(std::mem::offset_of!(Grouped<Native>, counts), 240);
    assert_eq!(std::mem::offset_of!(Grouped<Native>, overflow_head), 248);
    assert_eq!(max_insert, 7);
    assert_eq!(max_delete, 8);
    (made, transfers, max_insert, max_delete)
}

fn enumeration(
    m: usize,
    n: usize,
    depth: usize,
    used: u32,
    positions: &mut [usize; M],
    ordinal: &mut u128,
) {
    if depth == n {
        // Independent lexicographic enumeration fixes the expected ordinal;
        // this is stronger than mutually consistent rank/unrank round trips.
        assert_eq!(rank(m, &positions[..n]), *ordinal);
        assert_eq!(&unrank(m, n, *ordinal)[..n], &positions[..n]);
        *ordinal += 1;
        return;
    }
    for position in 0..m {
        if used & (1 << position) == 0 {
            positions[depth] = position;
            enumeration(m, n, depth + 1, used | (1 << position), positions, ordinal);
        }
    }
}

struct Native {
    serial: u64,
    drop_count: Arc<AtomicUsize>,
}

struct BenchNative {
    serial: u64,
    payload: [u64; 7],
}

// A single compile-time harness supplies identical local operations. This
// trait is not stored in either representation and uses no dynamic dispatch.
trait Local: Sized {
    fn empty() -> Self;
    fn add(&mut self, value: Box<BenchNative>, tag: u16, future: u8);
    fn take(&mut self, slot: usize) -> Box<BenchNative>;
    fn owners(&self) -> &[Option<Box<BenchNative>>; M];
    fn tags(&self) -> &[u16; M];
    fn future_by_slot(&self) -> [u8; M];
}

impl Local for Window<BenchNative> {
    fn empty() -> Self {
        Self::new()
    }
    fn add(&mut self, value: Box<BenchNative>, tag: u16, future: u8) {
        self.insert(value, tag, future);
    }
    fn take(&mut self, slot: usize) -> Box<BenchNative> {
        self.remove(slot).0
    }
    fn owners(&self) -> &[Option<Box<BenchNative>>; M] {
        &self.owners
    }
    fn tags(&self) -> &[u16; M] {
        &self.tags
    }
    fn future_by_slot(&self) -> [u8; M] {
        let image = self.image();
        let mut result = [0; M];
        for j in 0..image.len {
            result[image.positions[j]] = ((image.message >> (BITS * j)) & 7) as u8;
        }
        result
    }
}

impl Local for Grouped<BenchNative> {
    fn empty() -> Self {
        Self::new()
    }
    fn add(&mut self, value: Box<BenchNative>, tag: u16, future: u8) {
        self.insert(value, tag, future);
    }
    fn take(&mut self, slot: usize) -> Box<BenchNative> {
        self.remove(slot).0
    }
    fn owners(&self) -> &[Option<Box<BenchNative>>; M] {
        &self.owners
    }
    fn tags(&self) -> &[u16; M] {
        &self.tags
    }
    fn future_by_slot(&self) -> [u8; M] {
        let starts = self.boundaries();
        let mut result = [0; M];
        for class in 0..8 {
            result[starts[class]..starts[class + 1]].fill(class as u8);
        }
        result
    }
}

fn check_bench<T: Local>(tables: &[T], expected: &[[u8; M]]) -> u64 {
    let mut checksum = 0_u64;
    for (tile, table) in tables.iter().enumerate() {
        let futures = table.future_by_slot();
        let mut seen = 0_u32;
        for (slot, &future) in futures.iter().enumerate() {
            let owner = table.owners()[slot].as_ref().unwrap();
            let key = owner.serial as usize % M;
            assert_eq!(owner.serial as usize / M, tile);
            assert_eq!(table.tags()[slot], 0x8000 | key as u16);
            assert_eq!(future, expected[tile][key]);
            assert_eq!(owner.payload, [owner.serial; 7]);
            assert_eq!(seen & (1 << key), 0);
            seen |= 1 << key;
            checksum = checksum.wrapping_add(owner.serial.wrapping_mul(17) ^ u64::from(future));
        }
        assert_eq!(seen, (1 << M) - 1);
    }
    checksum
}

fn bench_one<T: Local>(label: &str, tile_count: usize, round: usize) {
    use std::hint::black_box;
    use std::time::Instant;
    let mut expected: Vec<[u8; M]> = (0..tile_count)
        .map(|tile| std::array::from_fn(|key| ((tile * 31 + key * 7) & 7) as u8))
        .collect();
    let begin = Instant::now();
    let mut tables: Vec<T> = (0..tile_count).map(|_| T::empty()).collect();
    for (tile, table) in tables.iter_mut().enumerate() {
        for key in 0..M {
            let serial = (tile * M + key) as u64;
            let value = Box::new(BenchNative {
                serial,
                payload: [serial; 7],
            });
            table.add(value, 0x8000 | key as u16, expected[tile][key]);
        }
    }
    black_box(&mut tables);
    let elapsed = begin.elapsed().as_nanos() as f64;
    let checksum = check_bench(&tables, &expected);
    let operations = tile_count * M;
    println!(
        "{label},{tile_count},{round},build,insert,{operations},{:.6},{checksum}",
        elapsed / operations as f64
    );

    // The decoder must observe both physical owner words and future labels.
    // Native fields are not read in this loop. This is a batch routing pass,
    // not an individual-service-latency or complete-resize measurement.
    let passes = 32;
    let mut route_checksum = 0_usize;
    let begin = Instant::now();
    for _ in 0..passes {
        for table in &tables {
            let table = black_box(table);
            let futures = table.future_by_slot();
            for (slot, &future) in futures.iter().enumerate() {
                let address =
                    std::ptr::from_ref(table.owners()[slot].as_ref().unwrap().as_ref()).addr();
                route_checksum = route_checksum
                    .wrapping_add(address.rotate_left(u32::from(future)) ^ usize::from(future));
            }
        }
    }
    black_box(route_checksum);
    let elapsed = begin.elapsed().as_nanos() as f64;
    let operations = passes * tile_count * M;
    println!(
        "{label},{tile_count},{round},decode,routed_record,{operations},{:.6},{route_checksum}",
        elapsed / operations as f64
    );

    let operations = tile_count * M * 2;
    let begin = Instant::now();
    for operation in 0..operations {
        let key = operation % M;
        let tile = (operation / M) % tile_count;
        let tag = 0x8000 | key as u16;
        let table = &mut tables[tile];
        // Same exact local lookup contract and trace in both representations.
        // Distinct benchmark tags find one candidate; native equality verifies
        // it. All-tag-collision correctness is checked in the separate oracle.
        let slot = table
            .tags()
            .iter()
            .position(|&candidate| candidate == tag)
            .unwrap();
        let old = table.take(slot);
        assert_eq!(old.serial as usize, tile * M + key);
        drop(old);
        let serial = (tile * M + key) as u64;
        let future = (((operation * 13 + key * 5) >> 3) & 7) as u8;
        table.add(
            Box::new(BenchNative {
                serial,
                payload: [serial; 7],
            }),
            tag,
            future,
        );
        expected[tile][key] = future;
    }
    black_box(&mut tables);
    let elapsed = begin.elapsed().as_nanos() as f64;
    let checksum = check_bench(&tables, &expected);
    println!(
        "{label},{tile_count},{round},churn,delete_insert_pair,{operations},{:.6},{checksum}",
        elapsed / operations as f64
    );
    // Final destruction is outside the build/decode/churn timers. Churn itself
    // includes one destruction and allocation per logical update.
}

fn benchmark(args: &[String]) {
    let sizes: Vec<usize> = args
        .get(2)
        .map_or("128,4096", String::as_str)
        .split(',')
        .map(|s| s.parse().unwrap())
        .collect();
    let rounds: usize = args.get(3).map_or("6", String::as_str).parse().unwrap();
    println!("structure,tiles,round,scenario,unit,operations,ns_per_operation,checksum");
    for tiles in sizes {
        assert!(tiles > 0);
        for round in 0..rounds {
            if round & 1 == 0 {
                bench_one::<Window<BenchNative>>("permutation3", tiles, round);
                bench_one::<Grouped<BenchNative>>("grouped40", tiles, round);
            } else {
                bench_one::<Grouped<BenchNative>>("grouped40", tiles, round);
                bench_one::<Window<BenchNative>>("permutation3", tiles, round);
            }
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.drop_count.fetch_add(1, Ordering::Relaxed);
    }
}

fn random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn main() {
    let arguments: Vec<_> = std::env::args().collect();
    if arguments.get(1).is_some_and(|arg| arg == "--bench") {
        benchmark(&arguments);
        return;
    }
    let mut enumerated = 0_u128;
    for m in 1..=8 {
        for n in 0..=m {
            let mut ordinal = 0;
            enumeration(m, n, 0, 0, &mut [0; M], &mut ordinal);
            assert_eq!(ordinal, falling(m, n));
            enumerated += ordinal;
        }
    }
    let mut capacity_cases = 0;
    for m in 1..=M {
        for bits in 1..=3 {
            let full_eligible = falling(m, m) >= (1_u128 << (bits * m));
            let all_eligible = (0..=m).all(|n| falling(m, n) >= (1_u128 << (bits * n)));
            assert_eq!(full_eligible, all_eligible);
            capacity_cases += 1;
        }
    }
    let min_three_bits = (1..=M)
        .find(|&m| falling(m, m) >= (1_u128 << (3 * m)))
        .unwrap();
    assert_eq!(min_three_bits, 20);
    assert!(falling(24, 24) >= 1_u128 << 72);
    // Pure permutation can occasionally move less than grouped counts.
    assert_eq!(unrank(24, 1, 3)[0], 3);
    assert_eq!(&unrank(24, 2, 25)[..2], &[1, 3]);
    let prefix_count_cases = verify_prefix_counts();

    let drop_count = Arc::new(AtomicUsize::new(0));
    let mut window = Window::new();
    let mut expected = BTreeMap::new();
    let mut rng = 0x243f_6a88_85a3_08d3;
    let mut made = 0;
    let mut total_changed = 0;
    let mut total_transfers = 0;
    let mut total_cycles = 0;
    let mut max_changed = 0;
    let mut max_transfers = 0;
    let mut over_two = 0;
    for step in 0..20_000_u64 {
        let input = random(&mut rng);
        let work = if expected.is_empty() || (expected.len() < M && input & 3 != 0) {
            let owner = Box::new(Native {
                serial: step,
                drop_count: drop_count.clone(),
            });
            let address = std::ptr::from_ref(owner.as_ref()).addr();
            let future = ((input >> 17) & 7) as u8;
            // Every explicit fingerprint is identical in this trace. It is
            // not a hidden side channel for the independently chosen bits.
            let work = window.insert(owner, 0x8001, future);
            assert!(expected.insert(address, (future, step)).is_none());
            made += 1;
            work
        } else {
            let ordinal = (input as usize) % expected.len();
            let address = *expected.keys().nth(ordinal).unwrap();
            let slot = window
                .owners
                .iter()
                .position(|o| {
                    o.as_ref()
                        .is_some_and(|o| std::ptr::from_ref(o.as_ref()).addr() == address)
                })
                .unwrap();
            let (owner, work) = window.remove(slot);
            assert_eq!(owner.serial, expected.remove(&address).unwrap().1);
            drop(owner);
            work
        };
        total_changed += work.changed_survivors;
        total_transfers += work.survivor_transfers;
        total_cycles += work.cycles;
        max_changed = max_changed.max(work.changed_survivors);
        max_transfers = max_transfers.max(work.survivor_transfers);
        over_two += usize::from(work.changed_survivors > 2);
        let image = window.image();
        assert_eq!(image.len, expected.len());
        for j in 0..image.len {
            let (future, serial) = expected[&image.addresses[j]];
            assert_eq!(((image.message >> (3 * j)) & 7) as u8, future);
            let owner = window.owners[image.positions[j]].as_ref().unwrap();
            assert_eq!(
                std::ptr::from_ref(owner.as_ref()).addr(),
                image.addresses[j]
            );
            assert_eq!(owner.serial, serial);
            assert_eq!(window.tags[image.positions[j]], 0x8001);
        }
        assert_eq!(drop_count.load(Ordering::Relaxed), made - expected.len());
    }
    drop(window);
    assert_eq!(drop_count.load(Ordering::Relaxed), made);
    assert_eq!(total_transfers, total_changed + total_cycles);
    assert!(over_two > 0);
    assert_eq!(std::mem::size_of::<Option<Box<Native>>>(), 8);
    assert_eq!(std::mem::offset_of!(Window<Native>, tags), 192);
    assert_eq!(std::mem::align_of::<Window<Native>>(), 64);
    assert_eq!(std::mem::size_of::<Window<Native>>(), 256);
    let (grouped_made, grouped_transfers, grouped_insert, grouped_delete) = verify_grouped();
    println!(
        "{{\"injections_independently_enumerated\":{enumerated},\"capacity_models\":{capacity_cases},\"minimum_slots_for_three_bits\":{min_three_bits},\"prefix_count_vectors\":{prefix_count_cases},\"native_operations_each\":20000,\"native_constructed_and_destroyed\":{made},\"changed_survivors\":{total_changed},\"survivor_transfers\":{total_transfers},\"cycles\":{total_cycles},\"max_changed_survivors\":{max_changed},\"max_survivor_transfers\":{max_transfers},\"operations_exceeding_two_moves\":{over_two},\"grouped_constructed_and_destroyed\":{grouped_made},\"grouped_transfers\":{grouped_transfers},\"grouped_max_insert_moves\":{grouped_insert},\"grouped_max_delete_moves\":{grouped_delete},\"tile_bytes_each\":256,\"tag_offset\":192,\"status\":\"passed\",\"note\":\"Movement counts depend on allocator address order; no CPU timing claim\"}}"
    );
}
