use nazo_state::Store;
use std::hash::{BuildHasherDefault, DefaultHasher};
use std::time::{Duration, Instant};

const KEYS: usize = 131_072;
const CHOSEN: usize = 1_310;
const SHARDS: usize = 256;
const CALLERS: usize = 4;
const EVENTS: usize = 10;
const PERIOD_MS: u64 = 100;

#[repr(C)]
#[derive(Default)]
struct Timespec {
    sec: i64,
    ns: i64,
}
unsafe extern "C" {
    fn clock_gettime(clock: i32, time: *mut Timespec) -> i32;
}
fn cpu(clock: i32) -> u64 {
    let mut time = Timespec::default();
    assert_eq!(unsafe { clock_gettime(clock, &mut time) }, 0);
    time.sec as u64 * 1_000_000_000 + time.ns as u64
}
fn wait_until(t: Instant) {
    while let Some(left) = t.checked_duration_since(Instant::now()) {
        if left > Duration::from_micros(100) {
            std::thread::sleep(left - Duration::from_micros(50));
        } else {
            std::hint::spin_loop();
        }
    }
}
fn memory() -> (u64, u64) {
    let text = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let field = |name| {
        text.lines()
            .find(|s| s.starts_with(name))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap()
    };
    (field("Rss:"), field("Pss:"))
}
fn percentile(xs: &mut [u64], per_mille: usize) -> u64 {
    let i = (xs.len() * per_mille).div_ceil(1000) - 1;
    *xs.select_nth_unstable(i).1
}
fn main() {
    let rate: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    assert!(rate >= 1000 && rate.is_multiple_of(CALLERS));
    let start_cpu = cpu(2);
    // Fixed routing for switchback comparisons; this hash is confined to the probe.
    let store =
        Store::with_hasher_and_shards(KEYS, SHARDS, BuildHasherDefault::<DefaultHasher>::default());
    for k in 0..KEYS {
        let mut bytes = vec![0u8; 64];
        bytes[..8].copy_from_slice(&(k as u64).to_le_bytes());
        store.insert(k, bytes);
    }
    let mut all_api = Vec::with_capacity(rate);
    let mut all_e2e = Vec::with_capacity(rate);
    let mut events = Vec::new();
    let mut cpu_foreground = 0;
    let mut cpu_background = 0;
    let mut last_done = Duration::ZERO;
    let (rss0, pss0) = memory();
    let before = cpu(2);
    let start = Instant::now() + Duration::from_millis(30);
    std::thread::scope(|s| {
        let bg = s.spawn(|| {
            let before = cpu(3);
            let mut event_rows = Vec::new();
            for round in 0..EVENTS {
                let arm = start + Duration::from_millis(round as u64 * PERIOD_MS + 10);
                let near = arm + Duration::from_millis(45);
                let far = start + Duration::from_secs(3600);
                wait_until(arm);
                let arm_cpu = cpu(3);
                for k in 0..CHOSEN {
                    assert!(store.set_expiration(&k, Some(near)));
                }
                for k in 0..CHOSEN {
                    assert!(store.set_expiration(&k, Some(far)));
                }
                let arm_ns = cpu(3) - arm_cpu;
                assert!(Instant::now() < near, "arming missed admission deadline");
                wait_until(near);
                let a = cpu(3);
                let t = Instant::now();
                let swept = store.sweep(SHARDS);
                let wall = t.elapsed();
                let work = cpu(3) - a;
                assert_eq!(swept.removed, 0);
                event_rows.push((
                    round,
                    t.duration_since(start),
                    wall,
                    work,
                    arm_ns,
                    swept.examined,
                ));
            }
            (event_rows, cpu(3) - before)
        });
        let mut workers = Vec::new();
        for id in 0..CALLERS {
            let store = &store;
            workers.push(s.spawn(move || {
                let mut api = Vec::with_capacity(rate / CALLERS);
                let mut e2e = Vec::with_capacity(rate / CALLERS);
                let before = cpu(3);
                for seq in (id..rate).step_by(CALLERS) {
                    let due =
                        start + Duration::from_nanos((seq as u64 * 1_000_000_000) / rate as u64);
                    wait_until(due);
                    let key = (seq.wrapping_mul(0x9e3779b9) ^ (seq >> 7)) % KEYS;
                    let t = Instant::now();
                    let result = store.read(&key, |v| {
                        v.map(|v| u64::from_le_bytes(v[..8].try_into().unwrap()))
                    });
                    let end = Instant::now();
                    assert_eq!(result, Some(key as u64));
                    api.push(end.duration_since(t).as_nanos() as u64);
                    e2e.push(end.duration_since(due).as_nanos() as u64);
                }
                (api, e2e, cpu(3) - before, Instant::now() - start)
            }));
        }
        for w in workers {
            let (mut api, mut e2e, work, last) = w.join().unwrap();
            all_api.append(&mut api);
            all_e2e.append(&mut e2e);
            cpu_foreground += work;
            last_done = last_done.max(last);
        }
        (events, cpu_background) = bg.join().unwrap();
    });
    let panel_cpu = cpu(2) - before;
    let (rss, pss) = memory();
    assert_eq!(store.sweep(SHARDS).examined, 0);
    assert_eq!(store.resident_len(), KEYS);
    for k in 0..KEYS {
        assert!(store.read(&k, |v| {
            v.is_some_and(|b| b.len() == 64 && b[..8] == (k as u64).to_le_bytes())
        }));
    }
    drop(store);
    let cpu_before_percentiles = cpu(2) - start_cpu;
    for (round, t, wall, work, arm, examined) in events {
        println!(
            "event,{round},{},{},{work},{arm},{examined}",
            t.as_nanos(),
            wall.as_nanos()
        );
    }
    let quant = |mut v: Vec<u64>| [950, 990, 999].map(|p| percentile(&mut v, p));
    let a = quant(all_api);
    let e = quant(all_e2e);
    println!(
        "run,{rate},{},{panel_cpu},{cpu_foreground},{cpu_background},{rss0},{pss0},{rss},{pss},{},{},{},{},{},{},{cpu_before_percentiles},{}",
        last_done.as_nanos(),
        a[0],
        a[1],
        a[2],
        e[0],
        e[1],
        e[2],
        cpu(2) - start_cpu
    );
}
