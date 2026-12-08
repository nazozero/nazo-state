//! Copy into examples/ in the pinned Nazo-State tree; see run.py.
use nazo_state::{Change, WriteStore};
use std::{
    fs, io,
    path::Path,
    time::{Duration, Instant},
};

fn key(i: usize) -> [u8; 8] {
    (i as u64).to_le_bytes()
}
fn shape(name: &str) -> (usize, usize, usize) {
    match name {
        "adjacent" => (32, 4096, 4096),
        "mixed" => (1024, 32, 4096),
        "interleave" => (8, 4096, 8192),
        "stream" => (4096, 4096, 4096),
        "tiny" => (64, 8, 65536),
        "wide" => (16, 262144, 96),
        "barrier" => (16, 4096, 8192),
        "tx" => (16, 512, 8192),
        _ => panic!("unknown shape"),
    }
}
fn make(dir: &Path, name: &str) -> io::Result<()> {
    let (keys, width, n) = shape(name);
    let db = WriteStore::open_with_shards(dir, 16)?;
    let mut value = vec![0x57; width];
    for i in 0..n {
        let id = if name == "adjacent" {
            (i / 32) % keys
        } else {
            i % keys
        };
        if name == "mixed" {
            let width = match i % 256 {
                0 => 262144,
                1 => 65536,
                2 => 65504,
                3..=31 => 8192,
                32..=127 => 512,
                _ => 16,
            };
            value.resize(width, 0xa3);
        }
        value[..8].copy_from_slice(&(i as u64).to_le_bytes());
        if name == "tx" || (name == "mixed" && i % 7 == 0) {
            let second = key((id + 7) % keys);
            db.transaction([key(id), second], |_| {
                (
                    [
                        Change::set(value.clone()),
                        if i % 3 == 0 {
                            Change::Delete
                        } else {
                            Change::set(value.clone())
                        },
                    ],
                    (),
                )
            })?;
        } else {
            db.put(&key(id), &value, None)?;
            if (name == "barrier" && i % 3 == 0) || (name == "mixed" && i % 23 == 0) {
                db.set_expiration(
                    &key(id),
                    Some(Instant::now() + Duration::from_secs(86400 * 10)),
                )?;
                db.set_expiration(&key(id), None)?;
            }
        }
    }
    db.sync()?;
    Ok(())
}
fn process_cpu_ns() -> u64 {
    #[repr(C)]
    struct Timespec {
        sec: std::ffi::c_long,
        nsec: std::ffi::c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(id: i32, result: *mut Timespec) -> i32;
    }
    let mut t = Timespec { sec: 0, nsec: 0 };
    // Linux CLOCK_PROCESS_CPUTIME_ID, includes all in-process workers.
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    t.sec as u64 * 1_000_000_000 + t.nsec as u64
}
fn digest(db: &WriteStore, keys: usize) -> io::Result<u64> {
    let mut h = 0xcbf29ce484222325u64;
    for id in 0..keys {
        db.read(&key(id), |v| {
            h = (h ^ v.map_or(u64::MAX, |x| x.len() as u64)).wrapping_mul(0x100000001b3);
            for &b in v.unwrap_or_default() {
                h = (h ^ b as u64).wrapping_mul(0x100000001b3);
            }
        })?;
    }
    Ok(h)
}
fn peak_kib() -> u64 {
    fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let dir = Path::new(&args[2]);
    let name = &args[3];
    if args[1] == "make" {
        return make(dir, name);
    }
    let cpu = process_cpu_ns();
    let t = Instant::now();
    let db = WriteStore::open_with_shards(dir, 16)?;
    let open = t.elapsed().as_nanos();
    let cp = process_cpu_ns() - cpu;
    let rss = peak_kib();
    let h = digest(&db, shape(name).0)?;
    let c2 = process_cpu_ns();
    let t2 = Instant::now();
    drop(db);
    println!(
        "{open},{cp},{rss},{},{},{h}",
        t2.elapsed().as_nanos(),
        process_cpu_ns() - c2
    );
    Ok(())
}
