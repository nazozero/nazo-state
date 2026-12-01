use nazo_state::Store;
use std::{
    env, fs,
    hint::black_box,
    os::raw::{c_int, c_long},
    sync::Barrier,
    thread,
    time::{Duration, Instant},
};

const SHARDS: usize = 256;
type Db = Store<usize, Box<[u8; 64]>>;

#[repr(C)]
struct Timespec {
    sec: c_long,
    nsec: c_long,
}
unsafe extern "C" {
    fn clock_gettime(id: c_int, result: *mut Timespec) -> c_int;
}
fn cpu(id: c_int) -> u64 {
    let mut ts = Timespec { sec: 0, nsec: 0 };
    assert_eq!(unsafe { clock_gettime(id, &mut ts) }, 0);
    ts.sec as u64 * 1_000_000_000 + ts.nsec as u64
}
fn process_cpu() -> u64 {
    cpu(2)
}
fn thread_cpu() -> u64 {
    cpu(3)
}
fn mem() -> (u64, u64) {
    let s = fs::read_to_string("/proc/self/smaps_rollup").expect("Linux smaps_rollup");
    let field = |name: &str| {
        s.lines()
            .find_map(|l| l.strip_prefix(name))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    (field("Rss:"), field("Pss:"))
}
fn payload(key: usize) -> [u8; 64] {
    let mut bytes = [(key as u8).wrapping_mul(17); 64];
    bytes[..8].copy_from_slice(&(key as u64).to_le_bytes());
    bytes
}
fn point(db: &Db, key: usize, exists: bool) {
    db.read(&key, |v| match v {
        Some(v) => {
            assert!(exists);
            assert_eq!(**v, payload(key));
        }
        None => assert!(!exists),
    });
}
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn pct(s: &[u64], permille: usize) -> u64 {
    if s.is_empty() {
        return 0;
    }
    s[(s.len() * permille).div_ceil(1000) - 1]
}
fn expected_gone(mode: &str, i: usize, ttl_keys: usize) -> bool {
    i < ttl_keys
        && match mode {
            "burst" | "sparse" => true,
            "far-majority" => i < ttl_keys / 100,
            "stagger" => i % 4 == 0,
            _ => false,
        }
}
fn main() {
    let args: Vec<_> = env::args().collect();
    let mode = args[1].as_str();
    let workers: usize = args[2].parse().unwrap();
    let n: usize = args[3].parse().unwrap();
    let ops: usize = args[4].parse().unwrap();
    let salt: u64 = args[5].parse().unwrap();
    assert!(workers >= 1 && n >= 1024 && n.is_multiple_of(workers) && ops.is_multiple_of(workers));
    let due = matches!(
        mode,
        "future" | "stale-renew" | "stale-cancel" | "sparse" | "burst" | "stagger" | "far-majority"
    );
    assert!(
        due || matches!(
            mode,
            "read" | "write" | "mix" | "ttl-mix" | "renew" | "cancel-rearm" | "dynamic"
        )
    );
    let cpu0 = process_cpu();
    let db = Db::with_shards(n, SHARDS);
    let ttl_keys = match mode {
        "burst" | "far-majority" => n,
        "renew" | "cancel-rearm" | "ttl-mix" => n,
        _ if due => n / 100,
        _ => 0,
    };
    for i in 0..n {
        db.insert(i, Box::new(payload(i)));
    }
    // Keep exact deadlines fixed for a trace. Verify setup completed while all were live.
    let near = Instant::now()
        + Duration::from_millis(if matches!(mode, "burst" | "far-majority") {
            500
        } else {
            130
        });
    let far = near + Duration::from_secs(3600);
    let phase_a = thread_cpu();
    for i in 0..ttl_keys {
        let t = match mode {
            "renew" | "cancel-rearm" | "ttl-mix" => far + Duration::from_micros((i % 257) as u64),
            "future" => far,
            "far-majority" if i >= n / 100 => far + Duration::from_nanos(i as u64),
            "stagger" => near + Duration::from_micros((i % 8) as u64),
            _ => near,
        };
        assert!(db.set_expiration(&i, Some(t)));
    }
    let assign_cpu = thread_cpu() - phase_a;
    let phase_b = thread_cpu();
    for i in 0..ttl_keys {
        let t = match mode {
            "stale-renew" => Some(far),
            "stale-cancel" => None,
            "stagger" if i % 4 == 1 => None,
            "stagger" if i % 4 >= 2 => Some(far + Duration::from_micros((i % 11) as u64)),
            _ => continue,
        };
        assert!(db.set_expiration(&i, t));
    }
    let reschedule_cpu = thread_cpu() - phase_b;
    if due {
        assert!(Instant::now() < near, "setup missed the deadline");
        thread::sleep((near + Duration::from_micros(10)).saturating_duration_since(Instant::now()));
    }
    let (rss_pre, pss_pre) = mem();
    let gate = Barrier::new(workers + 2);
    let epoch = Instant::now();
    let region_proc0 = process_cpu();
    let holder = &db;
    let barrier = &gate;
    let (mut samples, mut fg_cpu, mut last, mut expected) = (Vec::new(), 0, 0, Vec::new());
    let (examined, removed, maintenance_cpu, maint_start, maint_len, region_wall, region_cpu) =
        thread::scope(|scope| {
            let mut handles = Vec::new();
            for tid in 0..workers {
                handles.push(scope.spawn(move || {
                    let db = holder;
                    let width = n / workers;
                    let mut flags = if mode == "dynamic" {
                        vec![false; width]
                    } else {
                        Vec::new()
                    };
                    let mut sampled = Vec::with_capacity(ops / workers / 4 + 100);
                    barrier.wait();
                    let cpu0 = thread_cpu();
                    for j in 0..ops / workers {
                        let r =
                            mix(salt
                                ^ ((j * workers + tid) as u64).wrapping_mul(0x9e3779b97f4a7c15));
                        let lane = r as usize % width;
                        let i = lane * workers + tid;
                        // Sample independently from operation selection to avoid periodic read/write bias.
                        let stamp = ((r >> 60) & 3 == 0).then(Instant::now);
                        match mode {
                            "read" => point(db, i, true),
                            "write" => {
                                assert_eq!(
                                    *db.insert(i, Box::new(payload(i))).unwrap(),
                                    payload(i)
                                );
                            }
                            "mix" if (r >> 48) % 5 == 0 => {
                                assert_eq!(
                                    *db.insert(i, Box::new(payload(i))).unwrap(),
                                    payload(i)
                                );
                            }
                            "mix" => point(db, i, true),
                            "ttl-mix" => match (r >> 44) % 20 {
                                0 => {
                                    assert!(db.set_expiration(&i, None));
                                }
                                1..=2 => {
                                    assert!(db.set_expiration(
                                        &i,
                                        Some(far + Duration::from_micros((r >> 46) % 997))
                                    ));
                                }
                                3..=4 => {
                                    assert_eq!(
                                        *db.insert(i, Box::new(payload(i))).unwrap(),
                                        payload(i)
                                    );
                                }
                                _ => point(db, i, true),
                            },
                            "renew" => {
                                assert!(db.set_expiration(
                                    &i,
                                    Some(far + Duration::from_micros((r >> 46) % 997))
                                ));
                            }
                            "cancel-rearm" => {
                                assert!(db.set_expiration(&i, None));
                                assert!(db.set_expiration(
                                    &i,
                                    Some(far + Duration::from_micros((r >> 46) % 997))
                                ));
                            }
                            "dynamic" => {
                                let key = if flags[lane] { i + n } else { i };
                                let alt = if flags[lane] { i } else { i + n };
                                assert_eq!(*db.remove(&key).unwrap(), payload(key));
                                let v = Box::new(payload(alt));
                                let old = if r & (1 << 54) != 0 {
                                    db.insert_until(alt, v, far)
                                } else {
                                    db.insert(alt, v)
                                };
                                assert!(old.is_none());
                                flags[lane] = !flags[lane];
                            }
                            // Foreground reads and the independent sweep share the same shards/keys;
                            // no foreground removal masks the physical expiry oracle.
                            _ => point(db, i, !expected_gone(mode, i, ttl_keys)),
                        }
                        if let Some(t) = stamp {
                            sampled.push(t.elapsed().as_nanos() as u64);
                        }
                    }
                    let end = epoch.elapsed().as_nanos() as u64;
                    (sampled, thread_cpu() - cpu0, end, flags)
                }));
            }
            let m = scope.spawn(move || {
                barrier.wait();
                let start = epoch.elapsed().as_nanos() as u64;
                let cpu0 = thread_cpu();
                let stats = holder.sweep(SHARDS);
                let end = epoch.elapsed().as_nanos() as u64;
                (stats, thread_cpu() - cpu0, start, end - start)
            });
            let start = epoch.elapsed().as_nanos() as u64;
            gate.wait();
            for h in handles {
                let (v, c, e, f) = h.join().unwrap();
                samples.extend(v);
                fg_cpu += c;
                last = last.max(e);
                expected.push(f);
            }
            let (s, c, b, d) = m.join().unwrap();
            (
                s.examined,
                s.removed,
                c,
                b,
                d,
                last.max(b + d) - start,
                process_cpu() - region_proc0,
            )
        });
    let gone = (0..ttl_keys)
        .filter(|&i| expected_gone(mode, i, ttl_keys))
        .count();
    assert_eq!(removed, gone);
    let cleanup_cpu0 = thread_cpu();
    let final_pass = db.sweep(SHARDS);
    assert_eq!((final_pass.examined, final_pass.removed), (0, 0));
    assert_eq!(db.resident_len(), n - gone);
    for i in 0..n {
        let alt = mode == "dynamic" && expected[i % workers][i / workers];
        point(&db, i, !alt && !expected_gone(mode, i, ttl_keys));
        if mode == "dynamic" {
            point(&db, i + n, alt);
        }
    }
    let verify_cpu = thread_cpu() - cleanup_cpu0;
    let (rss_post, pss_post) = mem();
    let drop0 = thread_cpu();
    drop(db);
    let drop_cpu = thread_cpu() - drop0;
    let (rss_drop, pss_drop) = mem();
    samples.sort_unstable();
    black_box(&samples);
    println!(
        "{{\"mode\":\"{mode}\",\"workers\":{workers},\"keys\":{n},\"ops\":{ops},\"seed\":{salt},\"ttl_keys\":{ttl_keys},\"assign_cpu_ns\":{assign_cpu},\"reschedule_cpu_ns\":{reschedule_cpu},\"examined\":{examined},\"removed\":{removed},\"drain_examined\":{},\"drain_removed\":{},\"region_wall_ns\":{region_wall},\"region_cpu_ns\":{region_cpu},\"fg_thread_cpu_ns\":{fg_cpu},\"sweep_thread_cpu_ns\":{maintenance_cpu},\"sweep_wall_ns\":{maint_len},\"sweep_start_ns_since_thread_setup\":{maint_start},\"last_reader_end_ns_since_thread_setup\":{last},\"verify_drain_cpu_ns\":{verify_cpu},\"drop_cpu_ns\":{drop_cpu},\"internal_cpu_ns\":{},\"rss_pre_kib\":{rss_pre},\"pss_pre_kib\":{pss_pre},\"rss_post_kib\":{rss_post},\"pss_post_kib\":{pss_post},\"rss_after_drop_kib\":{rss_drop},\"pss_after_drop_kib\":{pss_drop},\"samples\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},\"max_ns\":{}}}",
        final_pass.examined,
        final_pass.removed,
        process_cpu() - cpu0,
        samples.len(),
        pct(&samples, 950),
        pct(&samples, 990),
        pct(&samples, 999),
        samples.last().unwrap_or(&0)
    );
}
