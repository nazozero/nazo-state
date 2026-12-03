// Linux, 64-bit. Compile once per engine/adapter with build.py.
include!(env!("NAZO_BENCH_ADAPTER"));

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Barrier;
use std::thread;
use std::time::Instant;

#[repr(C)]
struct Timespec {
    seconds: i64,
    nanoseconds: i64,
}

unsafe extern "C" {
    fn clock_gettime(clock: i32, time: *mut Timespec) -> i32;
}

fn process_cpu_ns() -> u64 {
    let mut time = Timespec { seconds: 0, nanoseconds: 0 };
    // Linux CLOCK_PROCESS_CPUTIME_ID counts user and kernel time for all threads.
    assert_eq!(unsafe { clock_gettime(2, &mut time) }, 0);
    time.seconds as u64 * 1_000_000_000 + time.nanoseconds as u64
}

fn proc_counter(path: &str, field: &str) -> u64 {
    fs::read_to_string(path).unwrap()
        .lines().find_map(|line| line.strip_prefix(field))
        .unwrap().split_whitespace().next().unwrap().parse().unwrap()
}

#[derive(Clone, Copy)]
struct Io {
    kernel_write_bytes: u64,
    write_call_bytes: u64,
}

impl Io {
    fn sample() -> Self {
        Self {
            kernel_write_bytes: proc_counter("/proc/self/io", "write_bytes:"),
            write_call_bytes: proc_counter("/proc/self/io", "wchar:"),
        }
    }
}

fn storage_bytes(path: &Path) -> io::Result<u64> {
    let mut total = 0;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_file() {
            total += entry.metadata()?.len();
        } else if kind.is_dir() {
            total += storage_bytes(&entry.path())?;
        }
    }
    Ok(total)
}

fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn disk_key(k: usize) -> Vec<u8> {
    mix(k as u64).to_le_bytes().into()
}

fn choose_key(op: usize, worker: usize, writers: usize, active: usize, seed: u64) -> usize {
    let index = mix(op as u64 ^ seed.wrapping_add(worker as u64 * 1237)) as usize;
    (index % (active / writers)) * writers + worker
}

fn value(templates: &[Vec<u8>], key: usize, revision: u64) -> Vec<u8> {
    let mut v = templates[key % templates.len()].clone();
    v[..8].copy_from_slice(&(key as u64).to_le_bytes());
    v[8..16].copy_from_slice(&revision.to_le_bytes());
    v
}

fn verify(db: &Backend, expected: &[u64], templates: &[Vec<u8>]) {
    for (k, revision) in expected.iter().copied().enumerate() {
        db.expect(disk_key(k), &value(templates, k, revision));
    }
}

#[derive(Clone, Copy)]
struct Span {
    start: u64,
    end: u64,
}

fn nanos_since(origin: Instant) -> u64 {
    origin.elapsed().as_nanos().try_into().unwrap()
}

fn quantile(sorted: &[u64], thousandths: usize) -> u64 {
    sorted[(sorted.len() * thousandths).div_ceil(1000) - 1]
}

fn report_latency(name: &str, mut samples: Vec<u64>) {
    samples.sort_unstable();
    println!("{name}_n\t{}", samples.len());
    if !samples.is_empty() {
        println!("{name}_max_ns\t{}", samples.last().unwrap());
        println!("{name}_p95_ns\t{}", quantile(&samples, 950));
        println!("{name}_p99_ns\t{}", quantile(&samples, 990));
    }
    // Require at least ten observations in the nominal top 0.1%.
    if samples.len() >= 10_000 {
        println!("{name}_p999_ns\t{}", quantile(&samples, 999));
    }
}

fn expected_values(keys: usize, writers: usize, rounds: usize, steps: usize, active: usize, seed: u64) -> Vec<u64> {
    let mut expected = vec![0; keys];
    for w in 0..writers {
        for op in 0..rounds * steps {
            expected[choose_key(op, w, writers, active, seed)] = op as u64 + 1;
        }
    }
    expected
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    assert_eq!(args.len(), 10, "DIR SHARDS KEYS ACTIVE VALUE_BYTES WRITERS ROUNDS STEPS SEED TIMED");
    let dir = PathBuf::from(&args[0]);
    let arg = |i: usize| args[i].parse::<usize>().unwrap();
    let (shards, keys, active, bytes, writers, rounds, steps) =
        (arg(1), arg(2), arg(3), arg(4), arg(5), arg(6), arg(7));
    let seed = args[8].parse::<u64>().unwrap();
    let timed: bool = args[9].parse().unwrap();
    assert!(keys >= active && active >= writers && active % writers == 0);
    assert!(bytes >= 16 && rounds > 0 && steps >= 2 && writers > 0);
    // Refuse to touch any existing path. The runner owns the temporary parent.

    let templates = (0..256_u64).map(|i| {
        let mut result = Vec::with_capacity(bytes);
        for word in 0..bytes.div_ceil(8) {
            result.extend_from_slice(&mix(seed ^ i.rotate_left(17) ^ word as u64).to_le_bytes());
        }
        result.truncate(bytes);
        result
    }).collect::<Vec<_>>();
    if let Ok(recovery) = std::env::var("PANEL_RECOVERY") {
        let io_before = Io::sample();
        let cpu_before = process_cpu_ns();
        let begin = Instant::now();
        let store = if recovery == "archive" {
            Backend::restore(&dir, shards)
        } else {
            Backend::open(&dir, shards)
        };
        let recovery_ns = nanos_since(begin);
        let recovery_cpu_ns = process_cpu_ns() - cpu_before;
        let io_after = Io::sample();
        let peak = proc_counter("/proc/self/status", "VmHWM:");
        verify(&store, &expected_values(keys,writers,rounds,steps,active,seed), &templates);
        store.close();
        println!("{recovery}_open_ns\t{recovery_ns}");
        println!("{recovery}_open_cpu_ns\t{recovery_cpu_ns}");
        println!("{recovery}_open_hwm_kib\t{peak}");
        println!("{recovery}_open_write_bytes\t{}", io_after.kernel_write_bytes - io_before.kernel_write_bytes);
        println!("{recovery}_open_wchar\t{}", io_after.write_call_bytes - io_before.write_call_bytes);
        println!("verified_{recovery}_reopen\t{keys}");
        if recovery == "archive" {
            println!("restored_file_bytes\t{}",storage_bytes(&dir.join("restored")).unwrap());
        }
        return;
    }
    fs::create_dir(&dir).unwrap();
    let life = Instant::now();
    let life_cpu = process_cpu_ns();
    let db = Backend::open(&dir, shards);
    for k in 0..keys {
        db.put(disk_key(k), value(&templates, k, 0));
    }
    db.save();
    db.close();
    let initial_size = storage_bytes(&dir).unwrap();
    let initial_gen = Backend::generations(&dir, shards);
    let db = Backend::open(&dir, shards);
    let start_round = Barrier::new(writers + 1);
    let mid_round = Barrier::new(writers + 1);
    let end_round = Barrier::new(writers + 1);
    let io_before = Io::sample();
    let cpu_before = process_cpu_ns();
    let origin = Instant::now();
    let mut saves = Vec::new();
    let samples = thread::scope(|scope| {
        let mut workers = Vec::new();
        for w in 0..writers {
            let (db, templates) = (&db, &templates);
            let (start, mid, end) = (&start_round, &mid_round, &end_round);
            workers.push(scope.spawn(move || {
                let mut spans = Vec::with_capacity(if timed { rounds * steps } else { 0 });
                for round in 0..rounds {
                    start.wait();
                    for n in 0..steps {
                        if n == steps / 2 {
                            mid.wait();
                        }
                        let op = round * steps + n;
                        let k = choose_key(op, w, writers, active, seed);
                        let key = disk_key(k);
                        let v = value(templates, k, op as u64 + 1);
                        if timed {
                            let start = nanos_since(origin);
                            db.put(key, v);
                            spans.push(Span { start, end: nanos_since(origin) });
                        } else {
                            db.put(key, v);
                        }
                    }
                    end.wait();
                }
                spans
            }));
        }
        for _ in 0..rounds {
            start_round.wait();
            mid_round.wait(); // Every writer completed half of this round before the cut.
            let start = nanos_since(origin);
            db.save();
            saves.push(Span { start, end: nanos_since(origin) });
            end_round.wait();
        }
        workers.into_iter().flat_map(|w| w.join().unwrap()).collect::<Vec<_>>()
    });
    // This final save includes every acknowledged write in each arm's stable prefix.
    let final_start = nanos_since(origin);
    db.save();
    let wall_ns = nanos_since(origin);
    let cpu_ns = process_cpu_ns() - cpu_before;
    let io_after = Io::sample();
    db.drain();
    let drained_wall_ns = nanos_since(origin);
    let drained_cpu_ns = process_cpu_ns() - cpu_before;
    let drained_io = Io::sample();
    let stats = db.stats();
    let pss_kib = proc_counter("/proc/self/smaps_rollup", "Pss:");
    let hot_hwm = proc_counter("/proc/self/status", "VmHWM:");
    let expected = expected_values(keys, writers, rounds, steps, active, seed);
    verify(&db, &expected, &templates);
    db.close();
    let final_size = storage_bytes(&dir).unwrap();
    let final_gen = Backend::generations(&dir, shards);
    if !initial_gen.is_empty() {
        let mut rotations = 0;
        for (id, (a,b)) in initial_gen.into_iter().zip(final_gen).enumerate() {
            println!("shard_{id}_initial_generation\t{a}");
            println!("shard_{id}_closed_generation\t{b}");
            rotations += b - a;
        }
        println!("physical_rotations\t{rotations}");
    }
    for recovery in Backend::RECOVERIES {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(&args).env("PANEL_RECOVERY", recovery).output().unwrap();
        assert!(result.status.success(), "recovery failed: {}", String::from_utf8_lossy(&result.stderr));
        print!("{}", String::from_utf8(result.stdout).unwrap());
    }
    for (label, val) in stats { println!("{label}\t{val}"); }
    let archive_size = if dir.join("archive").exists() { storage_bytes(&dir.join("archive")).unwrap() } else { 0 };
    let live_size = final_size - archive_size;
    let life_ns = nanos_since(life);
    let life_cpu_ns = process_cpu_ns() - life_cpu;
    let life_hwm = proc_counter("/proc/self/status", "VmHWM:");
    let ops = writers * steps * rounds;
    let metrics = [
        ("operations", ops as u64), ("value_bytes", bytes as u64), ("keys", keys as u64),
        ("active_keys", active as u64), ("writers", writers as u64), ("shards", shards as u64),
        ("rounds", rounds as u64), ("steps", steps as u64), ("seed", seed),
        ("timed", timed as u64), ("verified_live", keys as u64), 
        ("wall_ns", wall_ns), ("cpu_ns", cpu_ns), ("final_save_ns", wall_ns - final_start),
        ("life_ns", life_ns), ("life_cpu_ns", life_cpu_ns), 
        ("kernel_write_bytes", io_after.kernel_write_bytes - io_before.kernel_write_bytes),
        ("write_call_bytes", io_after.write_call_bytes - io_before.write_call_bytes),
        ("initial_file_bytes", initial_size), ("final_file_bytes", final_size),
        ("archive_bytes", archive_size), ("live_bytes", live_size),
        ("drained_wall_ns",drained_wall_ns), ("drained_cpu_ns",drained_cpu_ns),
        ("drained_write_bytes",drained_io.kernel_write_bytes - io_before.kernel_write_bytes),
        ("hot_hwm_kib", hot_hwm), ("life_hwm_kib", life_hwm), ("hot_final_pss_kib", pss_kib),
    ];
    for (key, val) in metrics {
        println!("{key}\t{val}");
    }
    for (round, save) in saves.iter().enumerate() {
        println!("save_{round}_ns\t{}", save.end - save.start);
    }
    if timed {
        let during = samples.iter().filter(|s| saves.iter().any(|b| s.end >= b.start && s.start <= b.end));
        report_latency("overlap", during.map(|s| s.end - s.start).collect());
        report_latency("all", samples.iter().map(|s| s.end - s.start).collect());
    }
}
