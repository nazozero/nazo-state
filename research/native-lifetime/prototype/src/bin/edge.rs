//! Fixed-count full native paths for tracing versus publication-edge support.
//! Instrumentation is identical in both feature builds; no payload Arc is used.
use native_lifetime_research::{Change, Collection, Domain, SnapshotGuard, ValueGuard};
use std::hash::{Hash, Hasher};
use std::hint::black_box;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

#[derive(PartialEq, Eq)]
struct Key<const COLLISION: bool>(usize);

impl<const COLLISION: bool> Hash for Key<COLLISION> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        if COLLISION {
            state.write_u8(0);
        } else {
            self.0.hash(state);
        }
    }
}

struct Counts {
    created: AtomicUsize,
    dropped: AtomicUsize,
    drops: Vec<AtomicU8>,
}

impl Counts {
    fn new(total: usize) -> Self {
        Self {
            created: AtomicUsize::new(0),
            dropped: AtomicUsize::new(0),
            drops: (0..total).map(|_| AtomicU8::new(0)).collect(),
        }
    }

    fn live(&self) -> usize {
        self.created.load(Relaxed) - self.dropped.load(Relaxed)
    }
}

struct Native<'a> {
    id: usize,
    version: usize,
    bytes: Box<[u8]>,
    counts: &'a Counts,
}

impl<'a> Native<'a> {
    fn new(version: usize, bytes: usize, counts: &'a Counts) -> Self {
        Self {
            id: counts.created.fetch_add(1, Relaxed),
            version,
            bytes: vec![version as u8; bytes].into_boxed_slice(),
            counts,
        }
    }

    fn check(&self, version: usize, probe: usize) -> u64 {
        assert_eq!(self.version, version);
        let byte = black_box(&self.bytes)[probe % self.bytes.len()];
        assert_eq!(byte, version as u8);
        assert_eq!(self.bytes[self.bytes.len() - 1], version as u8);
        black_box(
            (byte as u64)
                .wrapping_add(self.version as u64)
                .wrapping_add(self.id as u64),
        )
    }
}

impl Drop for Native<'_> {
    fn drop(&mut self) {
        assert_eq!(self.counts.drops[self.id].swap(1, Relaxed), 0);
        self.counts.dropped.fetch_add(1, Relaxed);
    }
}

enum Held<'a, 'counts, const COLLISION: bool> {
    Root(SnapshotGuard<'a, Key<COLLISION>, Native<'counts>>),
    Entry(ValueGuard<'a, Key<COLLISION>, Native<'counts>>),
}

impl<const COLLISION: bool> Held<'_, '_, COLLISION> {
    fn check(&self, key: usize, probe: usize) -> u64 {
        match self {
            Self::Root(root) => {
                let native = black_box(root).get(&Key(key)).unwrap();
                assert_eq!(native.id, key);
                native.check(0, probe)
            }
            Self::Entry(entry) => {
                let entry = black_box(entry);
                assert_eq!(entry.id, 0);
                entry.check(0, probe)
            }
        }
    }
}

#[derive(Default)]
struct Account {
    totals: Collection,
    calls: usize,
    elapsed_ns: u64,
    max_retained_views: usize,
    max_retained_objects: usize,
    max_retained_deaths: usize,
    max_indexed_owners: usize,
    max_indexed_owners_before_deaths: usize,
    max_examined_deaths_per_pass: usize,
}

impl Account {
    fn add(&mut self, c: Collection, elapsed_ns: u64) {
        if cfg!(all(
            feature = "edge-support",
            not(feature = "edge-ownership")
        )) {
            // This collector inserts arriving owners before visiting deaths.
            // No recovery or other owner-removal operation occurs in this run.
            self.max_indexed_owners_before_deaths = self
                .max_indexed_owners_before_deaths
                .max(self.totals.indexed_births - self.totals.reclaimed_objects + c.indexed_births);
        }
        self.calls += 1;
        self.elapsed_ns += elapsed_ns;
        self.totals.detached_views += c.detached_views;
        self.totals.reclaimed_views += c.reclaimed_views;
        self.totals.reclaimed_objects += c.reclaimed_objects;
        self.totals.marked_objects += c.marked_objects;
        self.totals.scanned_slots += c.scanned_slots;
        self.totals.examined_deaths += c.examined_deaths;
        self.totals.indexed_births += c.indexed_births;
        self.totals.historical_queries += c.historical_queries;
        self.totals.retained_views = c.retained_views;
        self.totals.retained_objects = c.retained_objects;
        self.totals.retained_deaths = c.retained_deaths;
        self.max_retained_views = self.max_retained_views.max(c.retained_views);
        self.max_retained_objects = self.max_retained_objects.max(c.retained_objects);
        self.max_retained_deaths = self.max_retained_deaths.max(c.retained_deaths);
        self.max_examined_deaths_per_pass =
            self.max_examined_deaths_per_pass.max(c.examined_deaths);
        if cfg!(all(
            feature = "edge-support",
            not(feature = "edge-ownership")
        )) {
            // No ownership-return operation occurs here. Every indexed owner
            // leaves this index only by a counted native reclamation.
            self.max_indexed_owners = self
                .max_indexed_owners
                .max(self.totals.indexed_births - self.totals.reclaimed_objects);
        }
    }
}

struct Args {
    keys: usize,
    bytes: usize,
    commits: usize,
    full: bool,
    root: bool,
    batch: usize,
}

fn run<const COLLISION: bool>(args: &Args) {
    let pin_ok = std::process::Command::new("taskset")
        .args(["-pc", "1", &std::process::id().to_string()])
        .output()
        .is_ok_and(|out| out.status.success());
    assert!(
        pin_ok,
        "affinity is required for this fixed-count experiment"
    );
    let mutations = args.commits * if args.full { args.keys } else { 1 };
    // The common diagnostic ledger is setup, not native ownership machinery.
    let counts = Counts::new(args.keys + mutations);
    let mut expected_versions = vec![0; args.keys];
    let mut expected_ids: Vec<_> = (0..args.keys).collect();
    let lifecycle_start = Instant::now();
    let domain = Domain::new(
        (0..args.keys)
            .map(|key| (Key::<COLLISION>(key), Native::new(0, args.bytes, &counts)))
            .collect(),
        2,
    );
    // Opaque actual receivers prevent LTO from treating local protocol state
    // as a private scalar. Inspect these native paths in the compiled binary.
    let mut reader = black_box(&domain).participant(0);
    let mut writer = black_box(&domain).participant(1);
    let mut collector = black_box(&domain).collector();
    let held = if args.root {
        Held::Root(black_box(&mut reader).snapshot())
    } else {
        Held::Entry(black_box(&mut reader).get(&Key(0)).unwrap())
    };
    let setup_ns = lifecycle_start.elapsed().as_nanos() as u64;
    let mut account = Account::default();
    let mut max_live_before_collection = counts.live();
    let mut checksum = 0u64;
    let operation_start = Instant::now();
    for op in 0..args.commits {
        // An odd stride permutes this experiment's power-of-two key space.
        // In the constant-hash case, sparse updates must not inspect only a
        // short initial prefix of the old directory's collision fibre.
        let key = op.wrapping_mul(104729) % args.keys;
        let guard = black_box(&mut writer).snapshot();
        if args.full {
            let changes = (0..args.keys)
                .map(|key| {
                    let native = Native::new(op + 1, args.bytes, &counts);
                    expected_versions[key] = op + 1;
                    expected_ids[key] = native.id;
                    Change::Put(Key(key), native)
                })
                .collect();
            black_box(guard).commit(changes).unwrap();
        } else {
            let native = Native::new(op + 1, args.bytes, &counts);
            expected_versions[key] = op + 1;
            expected_ids[key] = native.id;
            black_box(guard).try_replace(Key(key), native).unwrap();
        }
        {
            let current = black_box(&mut writer).get(&Key(key)).unwrap();
            assert_eq!(current.id, expected_ids[key]);
            checksum = checksum.wrapping_add(current.check(op + 1, op));
        }
        checksum = checksum.wrapping_add(held.check(key, op));
        max_live_before_collection = max_live_before_collection.max(counts.live());
        if (op + 1).is_multiple_of(args.batch) {
            let start = Instant::now();
            let collected = black_box(&mut collector).collect();
            account.add(collected, start.elapsed().as_nanos() as u64);
        }
    }
    if !args.commits.is_multiple_of(args.batch) {
        let start = Instant::now();
        let collected = black_box(&mut collector).collect();
        account.add(collected, start.elapsed().as_nanos() as u64);
    }
    let operation_wall_ns = operation_start.elapsed().as_nanos() as u64;
    let held_old = if args.root {
        if args.full {
            args.keys
        } else {
            args.commits.min(args.keys)
        }
    } else {
        1
    };
    let current_births = if args.full { args.keys } else { 1 };
    let partition = cfg!(feature = "edge-ownership");
    let held_live = counts.live();
    assert_eq!(held_live, args.keys + held_old);
    assert_eq!(account.totals.reclaimed_objects, mutations - held_old);
    assert_eq!(account.totals.retained_views, usize::from(args.root));
    assert_eq!(
        account.totals.retained_objects,
        if partition {
            held_old
        } else {
            args.keys + held_old - current_births
        }
    );
    if cfg!(feature = "edge-support") {
        assert_eq!(account.totals.retained_deaths, held_old);
    }
    let held_stats = account.totals;
    let held_collection_ns = account.elapsed_ns;
    let held_collection_calls = account.calls;
    let held_indexed_owners = if cfg!(all(
        feature = "edge-support",
        not(feature = "edge-ownership")
    )) {
        account.totals.indexed_births - account.totals.reclaimed_objects
    } else {
        0
    };
    checksum = checksum.wrapping_add(held.check(0, args.commits));
    drop(black_box(held));
    let final_start = Instant::now();
    let final_collection = black_box(&mut collector).collect();
    let final_drain_ns = final_start.elapsed().as_nanos() as u64;
    account.add(final_collection, final_drain_ns);
    assert_eq!(counts.live(), args.keys);
    assert_eq!(account.totals.detached_views, args.commits);
    assert_eq!(account.totals.reclaimed_views, args.commits);
    assert_eq!(account.totals.reclaimed_objects, mutations);
    assert_eq!(account.totals.retained_views, 0);
    assert_eq!(account.totals.retained_deaths, 0);
    assert_eq!(
        account.totals.retained_objects,
        if partition {
            0
        } else {
            args.keys - current_births
        }
    );
    if partition {
        assert_eq!(account.totals.indexed_births, 0);
    }
    {
        let current = black_box(&mut writer).snapshot();
        assert_eq!(current.len(), args.keys);
        for (key, native) in black_box(&current).iter() {
            let expected = std::mem::replace(&mut expected_ids[key.0], usize::MAX);
            assert_eq!(
                native.id, expected,
                "exact, unique key-to-native association"
            );
            checksum = checksum.wrapping_add(native.check(expected_versions[key.0], key.0));
        }
        assert!(expected_ids.iter().all(|&id| id == usize::MAX));
    }
    drop(collector);
    drop(writer);
    drop(reader);
    let drop_start = Instant::now();
    drop(black_box(domain));
    let domain_drop_ns = drop_start.elapsed().as_nanos() as u64;
    assert_eq!(counts.live(), 0);
    let created = counts.created.load(Relaxed);
    let dropped = counts.dropped.load(Relaxed);
    assert_eq!(created, args.keys + mutations);
    assert_eq!(created, dropped);
    for count in &counts.drops {
        assert_eq!(count.load(Relaxed), 1, "each native identity drops once");
    }
    let lifecycle_wall_ns = lifecycle_start.elapsed().as_nanos() as u64;
    let post_setup_wall_ns = lifecycle_wall_ns - setup_ns;
    let algorithm = if partition {
        if cfg!(feature = "release-narrowing") {
            "partition_release"
        } else {
            "partition_sc"
        }
    } else {
        match (
            cfg!(feature = "edge-support"),
            cfg!(feature = "release-narrowing"),
        ) {
            (true, true) => "edge_release",
            (false, true) => "trace_release",
            (true, false) => "edge_sc",
            (false, false) => "trace_sc",
        }
    };
    let held_mode = if args.root { "root" } else { "entry" };
    let pattern = if args.full { "full" } else { "sparse" };
    let hashes = if COLLISION { "constant" } else { "normal" };
    println!(
        concat!(
            "{{\"algorithm\":\"{}\",\"keys\":{},\"payload_bytes\":{},\"commits\":{},",
            "\"native_mutations\":{},\"pattern\":\"{}\",\"held\":\"{}\",\"hashes\":\"{}\",\"collection_batch\":{},",
            "\"pin_ok\":{},\"correct\":true,\"per_identity_drop_check\":true,\"created\":{},\"dropped\":{},\"checksum\":{},",
            "\"setup_ns\":{},\"operation_wall_ns\":{},\"held_collection_ns\":{},\"held_collection_calls\":{},",
            "\"final_drain_ns\":{},\"domain_drop_ns\":{},\"post_setup_wall_ns\":{},\"lifecycle_wall_ns\":{},",
            "\"max_live_before_collection\":{},\"held_live_objects\":{},\"held_retained_views\":{},\"held_retained_objects\":{},",
            "\"held_retained_deaths\":{},\"held_indexed_owners\":{},\"held_reclaimed_objects\":{},",
            "\"held_examined_deaths\":{},\"held_indexed_births\":{},\"held_historical_queries\":{},\"held_marked_objects\":{},",
            "\"collection_calls\":{},\"collection_ns\":{},\"detached_views\":{},\"reclaimed_views\":{},\"reclaimed_objects\":{},",
            "\"marked_objects\":{},\"scanned_slots\":{},\"examined_deaths\":{},\"indexed_births\":{},\"historical_queries\":{},",
            "\"final_retained_objects\":{},\"final_retained_deaths\":{},\"max_retained_views\":{},",
            "\"max_retained_objects\":{},\"max_retained_deaths\":{},\"max_indexed_owners\":{},",
            "\"max_indexed_owners_before_deaths\":{},\"max_examined_deaths_per_pass\":{}}}"
        ),
        algorithm,
        args.keys,
        args.bytes,
        args.commits,
        mutations,
        pattern,
        held_mode,
        hashes,
        args.batch,
        pin_ok,
        created,
        dropped,
        checksum,
        setup_ns,
        operation_wall_ns,
        held_collection_ns,
        held_collection_calls,
        final_drain_ns,
        domain_drop_ns,
        post_setup_wall_ns,
        lifecycle_wall_ns,
        max_live_before_collection,
        held_live,
        held_stats.retained_views,
        held_stats.retained_objects,
        held_stats.retained_deaths,
        held_indexed_owners,
        held_stats.reclaimed_objects,
        held_stats.examined_deaths,
        held_stats.indexed_births,
        held_stats.historical_queries,
        held_stats.marked_objects,
        account.calls,
        account.elapsed_ns,
        account.totals.detached_views,
        account.totals.reclaimed_views,
        account.totals.reclaimed_objects,
        account.totals.marked_objects,
        account.totals.scanned_slots,
        account.totals.examined_deaths,
        account.totals.indexed_births,
        account.totals.historical_queries,
        account.totals.retained_objects,
        account.totals.retained_deaths,
        account.max_retained_views,
        account.max_retained_objects,
        account.max_retained_deaths,
        account.max_indexed_owners,
        account.max_indexed_owners_before_deaths,
        account.max_examined_deaths_per_pass,
    );
}

fn main() {
    let argv: Vec<_> = std::env::args().collect();
    assert_eq!(
        argv.len(),
        8,
        "keys bytes commits sparse|full root|entry normal|constant batch"
    );
    let args = Args {
        keys: argv[1].parse().unwrap(),
        bytes: argv[2].parse().unwrap(),
        commits: argv[3].parse().unwrap(),
        full: argv[4] == "full",
        root: argv[5] == "root",
        batch: argv[7].parse().unwrap(),
    };
    assert!(args.keys > 0 && args.bytes > 0 && args.commits > 0 && args.batch > 0);
    assert!(
        args.keys.is_power_of_two(),
        "the sparse key stride must be a permutation"
    );
    assert!(matches!(argv[4].as_str(), "sparse" | "full"));
    assert!(matches!(argv[5].as_str(), "root" | "entry"));
    match argv[6].as_str() {
        "normal" => run::<false>(&args),
        "constant" => run::<true>(&args),
        _ => panic!("unknown hashing mode"),
    }
}
