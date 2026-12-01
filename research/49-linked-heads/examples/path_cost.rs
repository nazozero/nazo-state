//! Linux tmpfs end-to-end native API exercise. Run one fixture per fresh process.
#[allow(dead_code)]
#[path = "../src/format.rs"]
mod format;

use linked_heads::{Change, Native};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::hint::black_box;
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, Instant};

const B: u32 = 16;
const SCHEMA: u64 = 0x70617468;
type Db = Native<String, Value>;

#[derive(Serialize, Deserialize)]
struct Value {
    revision: u32,
    bytes: Vec<u8>,
}

fn value(revision: usize, n: usize) -> Value {
    Value {
        revision: revision.try_into().unwrap(),
        bytes: vec![0x5b; n],
    }
}

fn route(key: &str) -> u32 {
    let mut h = DefaultHasher::new();
    key.hash(&mut h);
    (h.finish() % u64::from(B)) as u32
}

fn paired(db: &Db, hot: &str, cold: &str, i: usize, deadline: Instant) -> io::Result<()> {
    db.transaction([hot.to_owned(), cold.to_owned()], |_| {
        (
            [
                Change::set(value(i, 32)),
                Change::until(value(i + 1, 32), deadline),
            ],
            (),
        )
    })
}

fn proc_field(path: &str, field: &str) -> u64 {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .find_map(|line| {
            line.strip_prefix(field)?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
        .unwrap()
}

fn cpu_ns() -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: t is valid output storage and the process CPU clock takes no other arguments.
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) },
        0
    );
    (t.tv_sec as u64) * 1_000_000_000 + t.tv_nsec as u64
}

fn memory(stage: &str) {
    println!(
        "memory {stage} {} {} {}",
        proc_field("/proc/self/smaps_rollup", "Rss:"),
        proc_field("/proc/self/smaps_rollup", "Pss:"),
        proc_field("/proc/self/status", "VmHWM:")
    );
}

fn distribution(stage: &str, ns: &mut [u64]) {
    // Original iteration order is retained in raw output before sorting.
    let raw: Vec<String> = ns.iter().map(u64::to_string).collect();
    println!("samples_ns {stage} {}", raw.join(","));
    ns.sort_unstable();
    let quantile = |q: usize| ns[(ns.len() * q).div_ceil(1000) - 1];
    println!(
        "distribution_ns {stage} {} {} {} {} {} {}",
        ns.len(),
        quantile(500usize),
        quantile(950),
        quantile(990),
        quantile(999),
        quantile(1000)
    );
}

fn sample(
    stage: &str,
    n: usize,
    mut action: impl FnMut(usize) -> io::Result<()>,
) -> io::Result<()> {
    let mut times = Vec::with_capacity(n);
    io::stdout().flush()?;
    let before_bytes = proc_field("/proc/self/io", "wchar:");
    let before_writes = proc_field("/proc/self/io", "syscw:");
    let before_cpu = cpu_ns();
    let start = Instant::now();
    for i in 0..n {
        let op = Instant::now();
        action(i)?;
        times.push(op.elapsed().as_nanos() as u64);
    }
    let elapsed = start.elapsed().as_nanos();
    let cpu = cpu_ns() - before_cpu;
    let bytes = proc_field("/proc/self/io", "wchar:") - before_bytes;
    let writes = proc_field("/proc/self/io", "syscw:") - before_writes;
    if matches!(stage, "read" | "keep" | "strict_open_drop") {
        assert_eq!(bytes, 0);
    }
    println!("stage {stage} {n} {elapsed} {cpu} {bytes} {writes}");
    memory(stage);
    distribution(stage, &mut times);
    Ok(())
}

// Counts every canonical inode once. A displaced member inside a still-linked
// transaction remains physically present in full, including its row headers.
fn census(path: &Path, stage: &str) -> io::Result<(HashSet<u64>, u64)> {
    let mut heads = Vec::new();
    let mut seen = HashSet::new();
    let mut raw_bytes = 0;
    let mut file_blocks = 0;
    let mut all_members = Vec::new();
    let mut stored_key_value_bytes = 0usize;
    let mut work_names = 0;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with("work-") {
            work_names += 1;
        }
    }
    assert_eq!(work_names, 0);
    for id in 0..B {
        let p = path.join(format!("h-{id}"));
        let stat = fs::metadata(&p)?;
        heads.push(stat.ino());
        if seen.insert(stat.ino()) {
            raw_bytes += stat.len();
            file_blocks += stat.blocks() * 512;
            let frames = format::decode(SCHEMA, &fs::read(p)?)?;
            for f in frames {
                let mut member_bytes = 16u64;
                for (key, cell) in f.entries {
                    member_bytes += (9 + key.len() + cell.value.len()) as u64
                        + if cell.expiry.is_some() { 8 } else { 0 };
                    // Timed cells prefix native postcard bytes with four deadline nanoseconds bytes.
                    let deadline_prefix = if cell.expiry.is_some() { 4 } else { 0 };
                    stored_key_value_bytes += key.len() + cell.value.len() - deadline_prefix;
                }
                all_members.push((stat.ino(), f.id, member_bytes));
            }
        }
    }
    let displaced_bytes = all_members
        .iter()
        .filter(|(ino, id, _)| heads[*id as usize] != *ino)
        .map(|(_, _, bytes)| bytes)
        .sum::<u64>();
    let config = fs::metadata(path.join("FORMAT"))?;
    let dir = fs::metadata(path)?;
    let names = fs::read_dir(path)?.count();
    // apparent includes immutable FORMAT and one copy of each distinct body.
    // allocated uses st_blocks (includes the directory); VFS slab unavailable.
    println!(
        "census {stage} {names} {} {} {} {} {} {} {}",
        seen.len(),
        raw_bytes + config.len(),
        file_blocks + config.blocks() * 512 + dir.blocks() * 512,
        displaced_bytes,
        stored_key_value_bytes,
        raw_bytes - stored_key_value_bytes as u64 + config.len(),
        dir.len()
    );
    Ok((seen, displaced_bytes))
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(args.len(), 3, "path_cost sparse|dense|pinned SAMPLES");
    let (rows, padding) = match args[1].as_str() {
        "sparse" => (1, 32),
        "dense" => (64, 32),
        "pinned" => (64, 4096),
        _ => panic!("unknown case"),
    };
    let n: usize = args[2].parse().unwrap();
    assert!((1000..=100_000).contains(&n));
    let mountinfo = fs::read_to_string("/proc/self/mountinfo")?;
    assert!(mountinfo.lines().any(
        |line| line.split_whitespace().nth(4) == Some("/dev/shm") && line.contains(" - tmpfs ")
    ));
    let path = Path::new("/dev/shm").join(format!("nazo-linked-heads-path-{}", std::process::id()));
    let keys: Vec<String> = (0..)
        .map(|n| format!("key-{n}"))
        .filter(|k| route(k) == 0)
        .take(rows)
        .collect();
    let cold = (0..)
        .map(|n| format!("cold-{n}"))
        .find(|k| route(k) == 1)
        .unwrap();
    let hot = &keys[0];
    let deadline = Instant::now() + Duration::from_secs(3600);
    println!(
        "fixture {} {B} {rows} {padding} {n} {}",
        args[1],
        keys.len() - 1
    );
    memory("start");
    let mut handle = None;
    sample("create", 1, |_| {
        handle = Some(Db::create(&path, B, SCHEMA)?);
        Ok(())
    })?;
    let db = handle.take().unwrap();
    sample("seed", 1, |_| {
        for key in keys.iter().skip(1) {
            db.insert(key.clone(), value(0, padding))?;
        }
        paired(&db, hot, &cold, n + 1, deadline)
    })?;
    census(&path, "seed")?;
    sample("pair", n, |i| paired(&db, hot, &cold, i, deadline))?;
    assert_eq!(
        fs::metadata(path.join("h-0"))?.ino(),
        fs::metadata(path.join("h-1"))?.ino()
    );
    let cold_owner = fs::metadata(path.join("h-1"))?.ino();
    census(&path, "pair")?;
    sample("hot", n, |i| {
        black_box(db.insert(hot.clone(), value(i, 32))?);
        Ok(())
    })?;
    let (_, retained) = census(&path, "hot")?;
    assert!(retained > 0);
    sample("read", n, |_| {
        db.read(hot.as_str(), |v| {
            black_box(v.unwrap().revision);
        })
    })?;
    sample("keep", n, |_| {
        db.transaction([hot.clone(), cold.clone()], |[a, b]| {
            black_box((a.unwrap().value.revision, b.unwrap().expires_at.unwrap()));
            ([Change::Keep, Change::Keep], ())
        })
    })?;
    drop(db);
    sample("strict_open_drop", n, |_| {
        drop(black_box(Db::open(&path, B, SCHEMA)?));
        Ok(())
    })?;
    let db = Db::open(&path, B, SCHEMA)?;
    sample("remove_cold", 1, |_| {
        assert_eq!(db.remove(cold.clone())?.unwrap().revision, n as u32);
        Ok(())
    })?;
    let (owners, retained) = census(&path, "reclaimed")?;
    assert!(!owners.contains(&cold_owner) && retained == 0);
    let mut remove_times = Vec::with_capacity(n);
    sample("pair_hot_remove_cycle", n, |i| {
        paired(&db, hot, &cold, i, deadline)?;
        db.insert(hot.clone(), value(i + 1, 32))?;
        let start = Instant::now();
        assert!(db.remove(cold.clone())?.is_some());
        remove_times.push(start.elapsed().as_nanos() as u64);
        Ok(())
    })?;
    distribution("remove_last_link_inside_cycle", &mut remove_times);
    let (_, retained) = census(&path, "cycles_complete")?;
    assert_eq!(retained, 0);
    drop(db);
    fs::remove_dir_all(path)?;
    Ok(())
}
