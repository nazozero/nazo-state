//! Four public, in-memory i64 counters; identical per-key totals in every layout.
use kevy_embedded::{Config, Store as Kevy};
use nazo_state::{Change, Store};
use serde_json::{Value, json};
use std::{hint::black_box, sync::Barrier, time::Instant};

type Key = [u8; 8];
const KEYS: [Key; 4] = [
    0u64.to_le_bytes(),
    1u64.to_le_bytes(),
    2u64.to_le_bytes(),
    3u64.to_le_bytes(),
];

enum Subject {
    Nazo(Store<Key, i64>),
    Kevy(Kevy),
}
impl Subject {
    fn new(name: &str) -> Self {
        match name {
            "nazo" => Self::Nazo(Store::with_shards(4, 256)),
            "kevy" => Self::Kevy(
                Kevy::open(Config::default().with_shards(256).with_ttl_reaper_manual()).unwrap(),
            ),
            _ => panic!("engine"),
        }
    }
    fn reset(&self) {
        for k in KEYS {
            match self {
                Self::Nazo(s) => {
                    s.insert(k, 0);
                }
                Self::Kevy(s) => {
                    s.set(&k, b"0").unwrap();
                }
            }
        }
    }
    #[inline]
    fn increment(&self, k: Key) -> i64 {
        match self {
            Self::Nazo(s) => s.update(k, |v| {
                let n = *v.unwrap().value + 1;
                (Change::set(n), n)
            }),
            Self::Kevy(s) => s.incr(&k).unwrap(),
        }
    }
    fn get(&self, k: Key) -> i64 {
        match self {
            Self::Nazo(s) => s.read(&k, |v| *v.unwrap()),
            Self::Kevy(s) => s
                .get_with(&k, |v| {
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
fn schedule(layout: &str, lane: usize) -> [usize; 4] {
    match layout {
        "owned" => [lane; 4],
        "same" => [0, 1, 2, 3],
        "offset" => std::array::from_fn(|j| (j + lane) & 3),
        _ => panic!("layout"),
    }
}
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn run<const SAMPLE: bool, const AUDIT: bool>(
    db: &Subject,
    cpus: &[usize],
    layout: &str,
    n: usize,
    seed: u64,
) -> Value {
    assert!(n.is_multiple_of(16) && n < u32::MAX as usize && cpus.len() == 4);
    let ready = Barrier::new(5);
    let go = Barrier::new(5);
    let done = Barrier::new(5);
    let release = Barrier::new(5);
    db.reset();
    let (results, wall, cpu) = std::thread::scope(|scope| {
        let handles: Vec<_> = cpus
            .iter()
            .enumerate()
            .map(|(lane, &cp)| {
                let (ready, go, done, release) = (&ready, &go, &done, &release);
                scope.spawn(move || {
                    pin(cp);
                    let keys = black_box(schedule(layout, lane));
                    // One randomized sample per 16 calls, separately for each lane.
                    let pos: Vec<_> = if SAMPLE {
                        (0..n / 16)
                            .map(|b| (mix(seed ^ ((lane as u64) << 48) ^ b as u64) & 15) as usize)
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let mut sampled = vec![0u64; if SAMPLE { n / 16 } else { 0 }];
                    let mut returned = vec![0u32; if AUDIT { n } else { 0 }];
                    for x in &mut sampled {
                        *black_box(x) = 0;
                    }
                    for x in &mut returned {
                        *black_box(x) = 0;
                    }
                    for j in 0..8192 {
                        black_box(db.increment(KEYS[keys[j & 3]]));
                    }
                    ready.wait();
                    go.wait();
                    let mut sums = [0u64; 4];
                    for j in 0..n {
                        let k = keys[j & 3];
                        let v = if SAMPLE && j & 15 == pos[j >> 4] {
                            let s = Instant::now();
                            let v = db.increment(KEYS[k]);
                            sampled[j >> 4] = s.elapsed().as_nanos() as u64;
                            v
                        } else {
                            db.increment(KEYS[k])
                        };
                        sums[k] += v as u64;
                        if AUDIT {
                            returned[j] = u32::try_from(v).unwrap();
                        }
                    }
                    let finished = Instant::now();
                    done.wait();
                    release.wait();
                    (lane, keys, sums, sampled, returned, finished)
                })
            })
            .collect();
        ready.wait();
        db.reset();
        let cpu0 = cpu_ns();
        let t0 = Instant::now();
        go.wait();
        done.wait();
        let cpu = cpu_ns() - cpu0;
        release.wait();
        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let wall = results
            .iter()
            .map(|(_, _, _, _, _, f)| f.duration_since(t0).as_nanos() as u64)
            .max()
            .unwrap();
        (results, wall, cpu)
    });
    let mut sums = [0u64; 4];
    let mut lat = Vec::new();
    let mut seen = if AUDIT {
        vec![vec![false; n + 1]; 4]
    } else {
        vec![]
    };
    for (_, keys, s, mut l, answers, _) in results {
        for k in 0..4 {
            sums[k] += s[k];
        }
        lat.append(&mut l);
        for (j, v) in answers.into_iter().enumerate() {
            let k = keys[j & 3];
            let v = v as usize;
            assert!(
                (1..=n).contains(&v) && !seen[k][v],
                "duplicate or out-of-range return"
            );
            seen[k][v] = true;
        }
    }
    let terminal: Vec<_> = KEYS.iter().map(|&k| db.get(k)).collect();
    assert_eq!(terminal, [n as i64; 4]);
    assert_eq!(sums, [(n as u64) * (n as u64 + 1) / 2; 4]);
    if AUDIT {
        assert!(seen.iter().all(|k| k[1..].iter().all(|b| *b)));
    }
    lat.sort_unstable();
    let q = |b: usize| {
        lat.get((lat.len() * b).div_ceil(1000).saturating_sub(1))
            .copied()
    };
    let calls = 4 * n;
    json!({"mode":if AUDIT{"exact-oracle"}else if SAMPLE{"sampled"}else{"untimed"},
        "layout":layout,"calls":calls,"wall_ns":wall,"process_cpu_ns":cpu,"cpu_ns_per_op":cpu as f64/calls as f64,
        "ops_per_sec":1e9*calls as f64/wall as f64,"terminal":terminal,"return_sums":sums,
        "sample_count":lat.len(),"sample_p95_ns":q(950),"sample_p99_ns":q(990),"sample_p999_ns":q(999),
        "full_return_permutation_verified":AUDIT})
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    assert_eq!(
        a.len(),
        7,
        "engine cpus lane-operations seed timing ordered-layouts"
    );
    let cpus: Vec<usize> = a[2].split(',').map(|x| x.parse().unwrap()).collect();
    let n = a[3].parse::<usize>().unwrap();
    let seed = a[4].parse::<u64>().unwrap();
    let db = Subject::new(&a[1]);
    for (position, layout) in a[6].split(',').enumerate() {
        let mut v = match a[5].as_str() {
            "untimed" => run::<false, false>(&db, &cpus, layout, n, seed),
            "sampled" => run::<true, false>(&db, &cpus, layout, n, seed),
            "exact-oracle" => run::<false, true>(&db, &cpus, layout, n, seed),
            _ => panic!("timing"),
        };
        v["engine"] = json!(a[1]);
        v["cpus"] = json!(cpus);
        v["seed"] = json!(seed);
        v["position"] = json!(position);
        println!("{v}");
    }
}
