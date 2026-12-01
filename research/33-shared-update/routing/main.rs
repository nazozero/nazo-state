//! #33 placement-controlled public-API counters (based on U b780a049).
use kevy_embedded::{Config, Store as Kevy};
use kevy_hash::KevyHash;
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

enum Subject {
    Nazo(Store<Key, i64>),
    Kevy(Kevy),
}
impl Subject {
    fn new(engine: &str) -> Self {
        match engine {
            "nazo" => Self::Nazo(Store::with_shards(64, 256)),
            "kevy" => Self::Kevy(
                Kevy::open(Config::default().with_shards(256).with_ttl_reaper_manual()).unwrap(),
            ),
            _ => panic!("unknown engine"),
        }
    }
    fn route(&self, key: &Key) -> usize {
        match self {
            Self::Nazo(s) => s.research_lock_address(key).0,
            Self::Kevy(_) => (key.kevy_hash() & 255) as usize,
        }
    }
    fn fill(&self) -> [[Key; 16]; 4] {
        let mut rows = [[Key::default(); 16]; 4];
        let mut counts = [0; 4];
        for index in 0..u64::MAX {
            let key = index.to_le_bytes();
            if let Some(row) = ROUTES.iter().position(|&r| r == self.route(&key)) {
                if counts[row] < 16 {
                    self.zero(key);
                    rows[row][counts[row]] = key;
                    counts[row] += 1;
                    if counts == [16; 4] {
                        break;
                    }
                }
            }
        }
        assert_eq!(counts, [16; 4]);
        rows
    }
    fn receipt(&self, rows: &[[Key; 16]; 4]) -> Value {
        match self {
            Self::Nazo(s) => {
                let locks: Vec<_> = rows
                    .iter()
                    .enumerate()
                    .map(|(r, row)| {
                        let lock = s.research_lock_address(&row[0]);
                        assert_eq!(lock.0, ROUTES[r]);
                        assert!(row.iter().all(|key| s.research_lock_address(key) == lock));
                        lock.1
                    })
                    .collect();
                let values: Vec<Vec<_>> = rows
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|k| s.read(k, |v| v.unwrap() as *const i64 as usize))
                            .collect()
                    })
                    .collect();
                json!({"actual_lock_addresses":locks,"resident_value_addresses":values})
            }
            Self::Kevy(s) => {
                let mut observed = [0; 4];
                let mut shard = 0;
                s.for_each_shard(|db| {
                    let keys = db.collect_keys(None, None);
                    if let Some(r) = ROUTES.iter().position(|&i| i == shard) {
                        assert!(
                            rows[r]
                                .iter()
                                .all(|k| keys.iter().any(|actual| k.as_slice() == actual))
                        );
                        observed[r] = keys.len();
                    } else {
                        assert!(keys.is_empty());
                    }
                    shard += 1;
                });
                assert_eq!(shard, 256);
                assert_eq!(observed, [16; 4]);
                json!({"enumerated_residents_per_target_shard":observed})
            }
        }
    }
    fn zero(&self, key: Key) {
        match self {
            Self::Nazo(s) => {
                s.insert(key, 0);
            }
            Self::Kevy(s) => {
                s.set(&key, b"0").unwrap();
            }
        }
    }
    #[inline]
    fn increment(&self, key: Key) -> i64 {
        match self {
            Self::Nazo(s) => s.update(key, |v| {
                let n = *v.unwrap().value + 1;
                (Change::set(n), n)
            }),
            Self::Kevy(s) => s.incr(&key).unwrap(),
        }
    }
    fn get(&self, key: Key) -> i64 {
        match self {
            Self::Nazo(s) => s.read(&key, |v| *v.unwrap()),
            Self::Kevy(s) => s
                .get_with(&key, |v| {
                    std::str::from_utf8(v.unwrap()).unwrap().parse().unwrap()
                })
                .unwrap(),
        }
    }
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
    assert_eq!(
        a.len(),
        8,
        "engine cpus calls_per_lane seed mode rate comma-ordered-cases"
    );
    let cpus: Vec<usize> = a[2].split(',').map(|s| s.parse().unwrap()).collect();
    assert_eq!(cpus.len(), LANES);
    assert!(cpus.iter().enumerate().all(|(i, c)| !cpus[..i].contains(c)));
    let n = a[3].parse().unwrap();
    let seed = a[4].parse::<u64>().unwrap();
    let rate = a[6].parse().unwrap();
    let db = Subject::new(&a[1]);
    let rows = db.fill();
    let receipt = db.receipt(&rows);
    let packed_row = (seed & 3) as usize;
    for (position, case) in a[7].split(',').enumerate() {
        let (place, layout) = case.split_once('-').unwrap();
        let keys: [Key; 16] = std::array::from_fn(|i| match place {
            "four" => rows[i / 4][(seed as usize & 3) * 4 + i % 4],
            "one" => rows[packed_row][i],
            _ => panic!("placement"),
        });
        let mut v = match a[5].as_str() {
            "plain" => run::<false, false, false>(&db, keys, layout, &cpus, n, seed, 0),
            "samples" => run::<true, false, false>(&db, keys, layout, &cpus, n, seed, 0),
            "audit" => run::<false, true, false>(&db, keys, layout, &cpus, n, seed, 0),
            "open" => run::<true, false, true>(&db, keys, layout, &cpus, n, seed, rate),
            _ => panic!("mode"),
        };
        v["engine"] = json!(a[1]);
        v["mode"] = json!(a[5]);
        v["case"] = json!(case);
        v["seed"] = json!(seed);
        v["position"] = json!(position);
        v["host_guest_cpus"] = json!(cpus);
        v["active_keys_u64"] = json!(keys.map(u64::from_le_bytes));
        v["key_shards"] = json!(keys.map(|k| db.route(&k)));
        if position == 0 {
            v["resident_keys_u64"] = json!(rows.map(|row| row.map(u64::from_le_bytes)));
            v["placement_receipt"] = receipt.clone();
        }
        println!("{v}");
    }
}
