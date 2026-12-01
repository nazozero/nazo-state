//! Exploratory full DurableStore control. No competitor ranking is inferred.
use hdrhistogram::Histogram;
use nazo_state::{Change, DurableStore};
use serde_json::json;
use std::hint::black_box;
use std::sync::{
    Arc, Barrier,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

type Engine = DurableStore<u64, Vec<u8>>;

fn cpu() -> f64 {
    let mut r: libc::rusage = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut r) }, 0);
    r.ru_utime.tv_sec as f64
        + r.ru_utime.tv_usec as f64 / 1e6
        + r.ru_stime.tv_sec as f64
        + r.ru_stime.tv_usec as f64 / 1e6
}
fn memory() -> serde_json::Value {
    let text = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let get = |name: &str| {
        text.lines().find_map(|s| {
            let mut w = s.split_whitespace();
            (w.next() == Some(name))
                .then(|| w.next()?.parse::<u64>().ok())
                .flatten()
        })
    };
    json!({"rss_kib":get("Rss:"),"pss_kib":get("Pss:")})
}
fn fill(v: &mut [u8], sequence: u64, owner: u64) {
    for (i, b) in v.iter_mut().enumerate().skip(16) {
        *b = (sequence.wrapping_mul(3) + owner.wrapping_mul(17) + i as u64 * 5) as u8;
    }
    v[..8].copy_from_slice(&sequence.to_le_bytes());
    v[8..16].copy_from_slice(&owner.to_le_bytes());
}
fn sequence(v: &[u8]) -> u64 {
    u64::from_le_bytes(v[..8].try_into().unwrap())
}
fn verify(v: &[u8], seq: u64, owner: u64, size: usize) {
    assert_eq!(v.len(), size);
    let mut expected = vec![0; size];
    fill(&mut expected, seq, owner);
    assert_eq!(v, expected);
}
struct Worker {
    role: &'static str,
    id: usize,
    count: u64,
    sum: u64,
    hist: Histogram<u64>,
    end_ns: u64,
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        10,
        "directory label work writers readers payload shards seconds pass"
    );
    let directory = &args[1];
    let label = &args[2];
    let work = &args[3];
    let writers: usize = args[4].parse().unwrap();
    let readers: usize = args[5].parse().unwrap();
    let size: usize = args[6].parse().unwrap();
    let shards: usize = args[7].parse().unwrap();
    let seconds: f64 = args[8].parse().unwrap();
    let sampled = args[9] == "latency";
    assert!(writers > 0 && size >= 16 && seconds > 0.0);
    assert!(["write", "tx2", "ttl"].contains(&work.as_str()));
    assert!(
        !std::path::Path::new(directory).exists(),
        "fresh directory required"
    );
    let engine = Arc::new(Engine::open_with_shards(directory, shards).unwrap());
    let deadline = Instant::now() + Duration::from_secs(3600);
    for id in 0..writers {
        for k in [id as u64 * 2, id as u64 * 2 + 1] {
            let mut v = vec![0; size];
            fill(&mut v, 0, k);
            if work == "ttl" {
                engine.insert_until(k, v, deadline).unwrap();
            } else {
                engine.insert(k, v).unwrap();
            }
        }
    }
    let ready = Arc::new(Barrier::new(writers + readers + 1));
    let start = Arc::new(Barrier::new(writers + readers + 1));
    let stop = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::new();
    // Every worker is created before timing. Histogram allocation is outside it.
    for id in 0..writers {
        let (engine, ready, start, stop) =
            (engine.clone(), ready.clone(), start.clone(), stop.clone());
        let work = work.clone();
        handles.push(std::thread::spawn(move || {
            let mut h = Histogram::<u64>::new_with_bounds(1, 300_000_000_000, 3).unwrap();
            let mut value = vec![0; size];
            let mut count = 0;
            let key = id as u64 * 2;
            ready.wait();
            start.wait();
            let begin = Instant::now();
            while !stop.load(Ordering::Acquire) {
                count += 1;
                let t = sampled.then(Instant::now);
                if work == "tx2" {
                    let mut a = vec![0; size];
                    let mut b = vec![0; size];
                    fill(&mut a, count, key);
                    fill(&mut b, count, key + 1);
                    engine
                        .transaction([key, key + 1], |_| ([Change::set(a), Change::set(b)], ()))
                        .unwrap();
                } else {
                    fill(&mut value, count, key);
                    let previous = if work == "ttl" {
                        engine.insert_until(key, value, deadline).unwrap()
                    } else {
                        engine.insert(key, value).unwrap()
                    };
                    value = previous.unwrap();
                }
                if let Some(t) = t {
                    h.record(t.elapsed().as_nanos().min(u64::MAX as u128) as u64)
                        .unwrap();
                }
            }
            Worker {
                role: "writer",
                id,
                count,
                sum: 0,
                hist: h,
                end_ns: begin.elapsed().as_nanos() as u64,
            }
        }));
    }
    for id in 0..readers {
        let (engine, ready, start, stop) =
            (engine.clone(), ready.clone(), start.clone(), stop.clone());
        handles.push(std::thread::spawn(move || {
            let mut h = Histogram::<u64>::new_with_bounds(1, 300_000_000_000, 3).unwrap();
            let mut count = 0_u64;
            let mut sum = 0_u64;
            ready.wait();
            start.wait();
            let begin = Instant::now();
            loop {
                // Fixed block bounds stop polling cost for very short reads.
                if stop.load(Ordering::Acquire) {
                    break;
                }
                for _ in 0..64 {
                    let t = sampled.then(Instant::now);
                    sum = sum.wrapping_add(
                        engine
                            .read(&0, |v| {
                                let v = v.unwrap();
                                assert_eq!(v.len(), size);
                                black_box(sequence(v).wrapping_add(u64::from(v[size - 1])))
                            })
                            .unwrap(),
                    );
                    count += 1;
                    if let Some(t) = t {
                        h.record(t.elapsed().as_nanos().min(u64::MAX as u128) as u64)
                            .unwrap();
                    }
                }
            }
            Worker {
                role: "reader",
                id,
                count,
                sum,
                hist: h,
                end_ns: begin.elapsed().as_nanos() as u64,
            }
        }));
    }
    ready.wait();
    let memory_pre = memory();
    let c0 = cpu();
    let t0 = Instant::now();
    start.wait();
    std::thread::sleep(Duration::from_secs_f64(seconds));
    stop.store(true, Ordering::Release);
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    let wall = t0.elapsed().as_secs_f64();
    let used_cpu = cpu() - c0;
    let memory_post = memory();
    let write_count: u64 = results
        .iter()
        .filter(|w| w.role == "writer")
        .map(|w| w.count)
        .sum();
    let read_count: u64 = results
        .iter()
        .filter(|w| w.role == "reader")
        .map(|w| w.count)
        .sum();
    for w in results.iter().filter(|w| w.role == "writer") {
        let k = w.id as u64 * 2;
        engine
            .read(&k, |v| verify(v.unwrap(), w.count, k, size))
            .unwrap();
        engine
            .read(&(k + 1), |v| {
                verify(
                    v.unwrap(),
                    if work == "tx2" { w.count } else { 0 },
                    k + 1,
                    size,
                )
            })
            .unwrap();
    }
    drop(engine);
    let reopened = Engine::open_with_shards(directory, shards).unwrap();
    for w in results.iter().filter(|w| w.role == "writer") {
        let k = w.id as u64 * 2;
        reopened
            .read(&k, |v| verify(v.unwrap(), w.count, k, size))
            .unwrap();
        reopened
            .read(&(k + 1), |v| {
                verify(
                    v.unwrap(),
                    if work == "tx2" { w.count } else { 0 },
                    k + 1,
                    size,
                )
            })
            .unwrap();
    }
    let roles: Vec<_> = results
        .iter()
        .map(|w| {
            json!({
                "role":w.role,"id":w.id,"count":w.count,"checksum":w.sum,"worker_wall_ns":w.end_ns,
                "samples":w.hist.len(),
                "p50_ns":(!w.hist.is_empty()).then(||w.hist.value_at_quantile(0.50)),
                "p95_ns":(!w.hist.is_empty()).then(||w.hist.value_at_quantile(0.95)),
                "p99_ns":(!w.hist.is_empty()).then(||w.hist.value_at_quantile(0.99)),
                "p999_ns":(w.hist.len()>=100_000).then(||w.hist.value_at_quantile(0.999)),
                "p999_qualified":w.hist.len()>=100_000,
                "max_ns":(!w.hist.is_empty()).then(||w.hist.max())
            })
        })
        .collect();
    println!(
        "{}",
        json!({"label":label,"work":work,"writers":writers,"readers":readers,
        "payload":size,"shards":shards,"pass":args[9],"requested_seconds":seconds,
        "wall_seconds_with_drain":wall,"process_cpu_seconds":used_cpu,
        "writer_ops":write_count,"reader_ops":read_count,"writer_tp":write_count as f64/wall,
        "reader_tp":read_count as f64/wall,"cpu_ns_per_all_completed_op":used_cpu*1e9/(write_count+read_count) as f64,
        "cpu_us_per_durable_write_including_readers":used_cpu*1e6/write_count as f64,
        "memory_pre":memory_pre,"memory_post":memory_post,"roles":roles,
        "final_and_clean_reopen_oracle":true,"physical_power_loss_test":false})
    );
}
