//! Identical-key four-to-sixteen-shard crossover.
use nazo_state::{Change, Store};
use serde_json::{Value, json};
use std::{
    hint::black_box,
    sync::{Barrier, OnceLock},
    time::{Duration, Instant},
};

type Key = [u8; 8];
const ROUTES: [usize; 4] = [0, 64, 128, 192];
const LANES: usize = 4;
const ACTIVE: usize = 16;

struct Subject(Store<Key, i64>);
impl Subject {
    fn route(&self, k: &Key) -> usize {
        self.0.research_lock_address(k).0
    }
    fn zero(&self, k: Key) {
        self.0.insert(k, 0);
    }
    fn get(&self, k: Key) -> i64 {
        self.0.read(&k, |v| *v.unwrap())
    }
    #[inline]
    fn increment(&self, k: Key) -> i64 {
        self.0.update(k, |v| {
            let n = *v.unwrap().value + 1;
            (Change::set(n), n)
        })
    }
}
fn next_key(cursor: &mut u64) -> Key {
    *cursor += 1;
    assert!(*cursor < 100_000_000);
    cursor.to_le_bytes()
}
fn pick(packed: &Subject, split: &Subject, cursor: &mut u64) -> [Key; 16] {
    let mut rows = [[Key::default(); 4]; 4];
    let mut counts = [0; 4];
    let mut taken = [false; 256];
    while counts != [4; 4] {
        let key = next_key(cursor);
        let Some(row) = ROUTES.iter().position(|&ix| ix == packed.route(&key)) else {
            continue;
        };
        let other = split.route(&key);
        if counts[row] < 4 && !ROUTES.contains(&other) && !taken[other] {
            rows[row][counts[row]] = key;
            counts[row] += 1;
            taken[other] = true;
        }
    }
    std::array::from_fn(|i| rows[i / 4][i % 4])
}
fn pin(cpu: usize) {
    assert!(cpu < libc::CPU_SETSIZE as usize);
    unsafe {
        let mut set = std::mem::zeroed::<libc::cpu_set_t>();
        libc::CPU_ZERO(&mut set);
        libc::CPU_SET(cpu, &mut set);
        assert_eq!(
            libc::sched_setaffinity(0, std::mem::size_of_val(&set), &set),
            0
        );
    }
}
fn cpu_ns() -> u64 {
    unsafe {
        let mut t = std::mem::zeroed::<libc::timespec>();
        assert_eq!(
            libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t),
            0
        );
        t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
    }
}
fn memory() -> (Option<u64>, Option<u64>) {
    let txt = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let kb = |field| {
        txt.lines()
            .find(|l| l.starts_with(field))
            .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
    };
    (kb("Rss:"), kb("Pss:"))
}
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn plan(layout: &str, lane: usize) -> [usize; 16] {
    std::array::from_fn(|j| match layout {
        "owned" => lane * 4 + (j & 3),
        "private" => (j & 3) * 4 + lane,
        "shared" => (j & 3) * 4 + (j >> 2),
        _ => panic!("layout"),
    })
}
fn quantiles(mut v: Vec<u64>) -> Value {
    if v.is_empty() {
        return Value::Null;
    }
    v.sort_unstable();
    let q = |p: usize| v[(v.len() * p).div_ceil(1000) - 1];
    json!({"n":v.len(),"p95_ns":q(950_usize),"p99_ns":q(990),"p999_ns":q(999)})
}
fn run<const SAMPLE: bool, const AUDIT: bool, const OPEN: bool>(
    db: &Subject,
    keys: [Key; ACTIVE],
    layout: &str,
    cpus: &[usize],
    n: usize,
    seed: u64,
    rate: u64,
) -> Value {
    assert!(n.is_multiple_of(16) && n > 0 && n <= u32::MAX as usize);
    for key in keys {
        db.zero(key);
    }
    let ready = Barrier::new(5);
    let go = Barrier::new(5);
    let done = Barrier::new(5);
    let release = Barrier::new(5);
    let epoch = OnceLock::<Instant>::new();
    let (workers, wall, cpu, mem) = std::thread::scope(|scope| {
        let handles: Vec<_> = cpus
            .iter()
            .enumerate()
            .map(|(lane, &cp)| {
                let (ready, go, done, release, epoch) = (&ready, &go, &done, &release, &epoch);
                scope.spawn(move || {
                    pin(cp);
                    let ids = black_box(plan(layout, lane));
                    let schedule = black_box(ids.map(|i| keys[i]));
                    let mut api = vec![0; if SAMPLE { n / 16 } else { 0 }];
                    let mut response = vec![0; if OPEN { n / 16 } else { 0 }];
                    let mut answers = vec![0; if AUDIT { n } else { 0 }];
                    let sample_idx: Vec<_> = (0..if SAMPLE { n / 16 } else { 0 })
                        .map(|b| (mix(seed ^ ((lane as u64) << 48) ^ b as u64) & 15) as usize)
                        .collect();
                    for x in &mut api {
                        *black_box(x) = 0;
                    }
                    for x in &mut response {
                        *black_box(x) = 0;
                    }
                    for x in &mut answers {
                        *black_box(x) = 0;
                    }
                    for j in 0..4096 {
                        black_box(db.increment(schedule[j & 15]));
                    }
                    ready.wait();
                    go.wait();
                    let start = *epoch.get().unwrap();
                    let mut sums = [0u64; ACTIVE];
                    for j in 0..n {
                        let pos = j & 15;
                        let due = if OPEN {
                            let target = start
                                + Duration::from_nanos(
                                    ((j * LANES + lane) as u64) * 1_000_000_000 / rate,
                                );
                            while Instant::now() < target {
                                std::hint::spin_loop();
                            }
                            Some(target)
                        } else {
                            None
                        };
                        let value = if SAMPLE && pos == sample_idx[j >> 4] {
                            let begin = Instant::now();
                            let v = db.increment(schedule[pos]);
                            let end = Instant::now();
                            api[j >> 4] = end.duration_since(begin).as_nanos() as u64;
                            if OPEN {
                                response[j >> 4] =
                                    end.duration_since(due.unwrap()).as_nanos() as u64;
                            }
                            v
                        } else {
                            db.increment(schedule[pos])
                        };
                        sums[ids[pos]] += value as u64;
                        if AUDIT {
                            answers[j] = value as u32;
                        }
                    }
                    let finish = Instant::now();
                    done.wait();
                    release.wait();
                    (ids, sums, api, response, answers, finish)
                })
            })
            .collect();
        ready.wait();
        for key in keys {
            db.zero(key);
        }
        let mem = memory();
        let cpu0 = cpu_ns();
        let start = Instant::now();
        epoch.set(start).unwrap();
        go.wait();
        done.wait();
        let cpu = cpu_ns() - cpu0;
        release.wait();
        let workers: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let wall = workers
            .iter()
            .map(|w| w.5.duration_since(start).as_nanos() as u64)
            .max()
            .unwrap();
        (workers, wall, cpu, mem)
    });
    let per_key = n * LANES / ACTIVE;
    let mut sums = [0u64; ACTIVE];
    let mut owners = vec![vec![u8::MAX; if AUDIT { per_key + 1 } else { 0 }]; ACTIVE];
    let mut api = Vec::new();
    let mut response = Vec::new();
    for (lane, (ids, part, mut a, mut r, answers, _)) in workers.into_iter().enumerate() {
        for i in 0..ACTIVE {
            sums[i] += part[i];
        }
        api.append(&mut a);
        response.append(&mut r);
        let mut last = [0usize; ACTIVE];
        for (j, v) in answers.into_iter().enumerate() {
            let id = ids[j & 15];
            let v = v as usize;
            assert!(v > last[id] && v <= per_key);
            last[id] = v;
            assert_eq!(owners[id][v], u8::MAX);
            owners[id][v] = lane as u8;
        }
    }
    let handoffs: Option<usize> = AUDIT.then(|| {
        owners
            .iter()
            .map(|v| {
                assert!(v[1..].iter().all(|&w| w < 4));
                v[1..].windows(2).filter(|p| p[0] != p[1]).count()
            })
            .sum()
    });
    for (k, s) in keys.iter().zip(sums) {
        assert_eq!(db.get(*k), per_key as i64);
        assert_eq!(s, (per_key as u64) * (per_key as u64 + 1) / 2);
    }
    let calls = n * LANES;
    json!({"layout":layout,"calls":calls,"wall_ns":wall,"cpu_ns":cpu,
        "ops_s":calls as f64*1e9/wall as f64,"cpu_ns_op":cpu as f64/calls as f64,
        "rss_kib_ready":mem.0,"pss_kib_ready":mem.1,"per_key_final":per_key,"api":quantiles(api),
        "response":quantiles(response),"offered_ops_s":if OPEN {Some(rate)} else {None},
        "exact_key_owner_changes":handoffs,"adjacent_returns":calls-ACTIVE})
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    assert_eq!(a.len(), 5, "cpus calls_per_lane seed mode");
    let cpus: Vec<usize> = a[1].split(',').map(|s| s.parse().unwrap()).collect();
    assert_eq!(cpus.len(), 4);
    assert!(cpus.iter().enumerate().all(|(i, c)| !cpus[..i].contains(c)));
    let n = a[2].parse().unwrap();
    let seed = a[3].parse::<u64>().unwrap();
    let stores: [Subject; 2] = std::array::from_fn(|_| Subject(Store::with_shards(1024, 256)));
    let mut cursor = 0;
    let sets = [
        pick(&stores[0], &stores[1], &mut cursor),
        pick(&stores[1], &stores[0], &mut cursor),
    ];
    let mut keys: Vec<_> = sets.iter().flatten().copied().collect();
    let mut occupancy = [[0; 256]; 2];
    for key in &keys {
        for (t, db) in stores.iter().enumerate() {
            occurrence(&mut occupancy[t], db, *key);
        }
    }
    for row in &occupancy {
        assert_eq!(row.iter().filter(|c| **c == 4).count(), 4);
        assert_eq!(row.iter().filter(|c| **c == 1).count(), 16);
    }
    while keys.len() < 80 {
        let key = next_key(&mut cursor);
        let ix = stores.each_ref().map(|db| db.route(&key));
        if (0..2).all(|t| (1..4).contains(&occupancy[t][ix[t]])) {
            keys.push(key);
            for t in 0..2 {
                occupancy[t][ix[t]] += 1;
            }
        }
    }
    for (t, db) in stores.iter().enumerate() {
        assert_eq!(occupancy[t].iter().filter(|c| **c == 4).count(), 20);
        for k in &keys {
            db.zero(*k);
        }
    }
    // Reverse each adjacent treatment pair on alternating seeds. Use both physical stores in both roles.
    let mut cases = vec![];
    for l in 0..2 {
        for q in 0..2 {
            for p in 0..2 {
                let set = q ^ ((seed as usize >> 1) & 1);
                let layout = if l ^ ((seed as usize >> 2) & 1) == 0 {
                    "private"
                } else {
                    "shared"
                };
                let split = p ^ ((seed as usize + set + l) & 1);
                cases.push((set, layout, split));
            }
        }
    }
    for (position, (set, layout, split)) in cases.into_iter().enumerate() {
        let table = set ^ split;
        let db = &stores[table];
        let key = sets[set];
        let routes = key.map(|k| db.route(&k));
        let cardinality = routes
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        assert_eq!(cardinality, if split == 1 { 16 } else { 4 });
        let mut v = match a[4].as_str() {
            "plain" => run::<false, false, false>(db, key, layout, &cpus, n, seed, 0),
            "samples" => run::<true, false, false>(db, key, layout, &cpus, n, seed, 0),
            "audit" => run::<false, true, false>(db, key, layout, &cpus, n, seed, 0),
            _ => panic!("mode"),
        };
        v["width"] = json!(cardinality);
        v["set"] = json!(set);
        v["table"] = json!(table);
        v["cpus"] = json!(cpus);
        v["seed"] = json!(seed);
        v["mode"] = json!(a[4]);
        v["position"] = json!(position);
        v["key_shards"] = json!(routes);
        v["active_keys"] = json!(key.map(u64::from_le_bytes));
        v["locks"] = json!(key.map(|k| db.0.research_lock_address(&k).1));
        v["values"] = json!(key.map(|k| db.0.read(&k, |v| v.unwrap() as *const i64 as usize)));
        if position == 0 {
            v["all_keys"] = json!(
                keys.iter()
                    .copied()
                    .map(u64::from_le_bytes)
                    .collect::<Vec<_>>()
            );
            v["all_shards"] = json!(
                stores
                    .each_ref()
                    .map(|s| keys.iter().map(|k| s.route(k)).collect::<Vec<_>>())
            );
        }
        println!("{v}");
    }
}
fn occurrence(counts: &mut [usize; 256], db: &Subject, key: Key) {
    counts[db.route(&key)] += 1;
}
