use nazo_state::{Change, DurableStore};
use std::ffi::{CString, c_char, c_int, c_void};
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::ptr;
use std::time::Instant;

#[link(name = "layout", kind = "static")]
unsafe extern "C" {
    fn db_open(path: *const c_char) -> *mut c_void;
    fn db_close(db: *mut c_void);
    fn db_change(
        db: *mut c_void,
        keys: *const u64,
        a: *const u8,
        b: *const u8,
        n: usize,
        old: *mut u64,
    );
    fn db_matches(db: *mut c_void, key: u64, data: *const u8, size: usize) -> c_int;
    fn process_time_ns() -> u64;
}
struct Lmdb(*mut c_void);
// LMDB environment + main DB handle permit concurrent calls; every transaction is thread-local.
unsafe impl Send for Lmdb {}
unsafe impl Sync for Lmdb {}
impl Drop for Lmdb {
    fn drop(&mut self) {
        unsafe { db_close(self.0) }
    }
}
enum Engine {
    Nazo(DurableStore<u64, Vec<u8>>),
    Mapped(Lmdb),
}

impl Engine {
    fn open(kind: &str, dir: &Path) -> Self {
        match kind {
            "nazo" => Self::Nazo(DurableStore::open(dir).unwrap()),
            "lmdb" => {
                let path = CString::new(dir.as_os_str().as_bytes()).unwrap();
                let db = Self::Mapped(Lmdb(unsafe { db_open(path.as_ptr()) }));
                File::open(dir).unwrap().sync_all().unwrap();
                db
            }
            _ => panic!("unknown engine"),
        }
    }
    fn change(&self, keys: [u64; 2], a: Vec<u8>, b: Option<Vec<u8>>) -> [u64; 2] {
        let size = a.len();
        match self {
            Self::Nazo(d) => d
                .transaction(keys, |entries| {
                    let old = entries.map(|e| {
                        e.map_or(0, |v| {
                            assert_eq!(v.value.len(), size);
                            u64::from_le_bytes(v.value[..8].try_into().unwrap())
                        })
                    });
                    ([Change::set(a), b.map_or(Change::Delete, Change::set)], old)
                })
                .unwrap(),
            Self::Mapped(d) => {
                let mut old = [0; 2];
                unsafe {
                    db_change(
                        d.0,
                        keys.as_ptr(),
                        a.as_ptr(),
                        b.as_ref().map_or(ptr::null(), |v| v.as_ptr()),
                        size,
                        old.as_mut_ptr(),
                    )
                };
                old
            }
        }
    }
    fn matches(&self, key: u64, expected: Option<&[u8]>) -> bool {
        match self {
            Self::Nazo(d) => d.read(&key, |v| v.map(Vec::as_slice) == expected).unwrap(),
            Self::Mapped(d) => unsafe {
                db_matches(
                    d.0,
                    key,
                    expected.map_or(ptr::null(), |s| s.as_ptr()),
                    expected.map_or(0, |s| s.len()),
                ) != 0
            },
        }
    }
}
const WIDTH: usize = 128;
fn payload(tag: u64, size: usize) -> Vec<u8> {
    let mut out = vec![0; size];
    let mut x = tag;
    for chunk in out.chunks_exact_mut(8) {
        chunk.copy_from_slice(&x.to_le_bytes());
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
    }
    out
}
fn step(worker: usize, t: usize) -> ([usize; 2], [u64; 2], [u64; 2]) {
    let pos = t % WIDTH;
    let epoch = t / WIDTH;
    let idx = [pos, WIDTH + (pos * 67 + epoch * 11) % WIDTH];
    let keys = idx.map(|i| (worker * WIDTH * 2 + i) as u64);
    let tag = ((worker as u64) << 48) + t as u64 * 2 + 1;
    (
        idx,
        keys,
        [
            tag,
            if (pos + epoch).is_multiple_of(4) {
                0
            } else {
                tag + 1
            },
        ],
    )
}
fn check_state(db: &Engine, workers: usize, count: usize, size: usize) -> bool {
    (0..workers).all(|worker| {
        let mut model = [0; WIDTH * 2];
        for t in 0..count {
            let (idx, _, tags) = step(worker, t);
            for i in 0..2 {
                model[idx[i]] = tags[i]
            }
        }
        model.into_iter().enumerate().all(|(i, tag)| {
            let value = (tag != 0).then(|| payload(tag, size));
            db.matches((worker * WIDTH * 2 + i) as u64, value.as_deref())
        })
    })
}
fn allocated(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap().blocks() * 512)
        .sum()
}
fn proc_number(file: &str, field: &str) -> i64 {
    fs::read_to_string(file)
        .ok()
        .and_then(|s| {
            s.lines().find_map(|line| {
                line.strip_prefix(field)?
                    .split_whitespace()
                    .next()?
                    .parse()
                    .ok()
            })
        })
        .unwrap_or(-1)
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        8,
        "engine directory workers ops-per-worker bytes probe phase"
    );
    let (kind, dir) = (&args[1], Path::new(&args[2]));
    let (workers, count, size): (usize, usize, usize) = (
        args[3].parse().unwrap(),
        args[4].parse().unwrap(),
        args[5].parse().unwrap(),
    );
    let probe = args[6] == "timed";
    let phase = &args[7];
    assert!(workers > 0 && count > 0 && size >= 8 && size % 8 == 0);
    let start = Instant::now();
    let life_cpu = unsafe { process_time_ns() };
    let wbytes = || proc_number("/proc/self/io", "write_bytes:");
    let write0 = wbytes();
    let db = Engine::open(kind, dir);
    if phase == "recover" {
        // External client sends KILL immediately after a returned ACK. A single writer
        // may have entered the following transaction; no second ACK was released to it.
        let recovered = if check_state(&db, workers, count, size) {
            count
        } else {
            assert!(check_state(&db, workers, count + 1, size));
            count + 1
        };
        println!("{recovered}");
        return;
    }
    let setup_ns = start.elapsed().as_nanos();
    let start_io = wbytes();
    let work = Instant::now();
    let cpu = unsafe { process_time_ns() };
    let mut latencies = std::thread::scope(|s| {
        let mut threads = Vec::new();
        for worker in 0..workers {
            let db = &db;
            threads.push(s.spawn(move || {
                let mut model = [0; WIDTH * 2];
                let mut samples = Vec::new();
                if probe {
                    samples.reserve_exact(count)
                }
                for t in 0..count {
                    let started = probe.then(Instant::now);
                    let (idx, keys, tags) = step(worker, t);
                    let a = payload(tags[0], size);
                    let b = (tags[1] != 0).then(|| payload(tags[1], size));
                    let old = db.change(keys, a, b);
                    assert_eq!(old, idx.map(|i| model[i]));
                    for i in 0..2 {
                        model[idx[i]] = tags[i]
                    }
                    if let Some(clock) = started {
                        samples.push(clock.elapsed().as_nanos() as u64)
                    }
                    if phase == "crash" {
                        assert_eq!(workers, 1);
                        println!("{}", t + 1);
                        io::stdout().flush().unwrap();
                        // Parent permits exactly one more submitted transaction at a time.
                        let mut line = String::new();
                        assert!(io::stdin().read_line(&mut line).unwrap() > 0);
                    }
                }
                samples
            }));
        }
        threads
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    let work_cpu = unsafe { process_time_ns() } - cpu;
    let work_ns = work.elapsed().as_nanos();
    let work_write = wbytes() - start_io;
    let before = allocated(dir);
    let rss = proc_number("/proc/self/smaps_rollup", "Rss:");
    let pss = proc_number("/proc/self/smaps_rollup", "Pss:");
    let closing = Instant::now();
    drop(db);
    let close_ns = closing.elapsed().as_nanos();
    // First warm-cache reopen before any explicit history reduction.
    let first = Instant::now();
    let db = Engine::open(kind, dir);
    let reopen_ns = first.elapsed().as_nanos();
    let verify = Instant::now();
    assert!(check_state(&db, workers, count, size));
    let verify_ns = verify.elapsed().as_nanos();
    let compact = Instant::now();
    // LMDB reuses freed pages as part of commits. Its high-water allocation stays charged.
    if let Engine::Nazo(d) = &db {
        d.checkpoint().unwrap()
    }
    let maintenance_ns = compact.elapsed().as_nanos();
    drop(db);
    let post = Instant::now();
    let db = Engine::open(kind, dir);
    let clean_reopen_ns = post.elapsed().as_nanos();
    assert!(check_state(&db, workers, count, size));
    drop(db);
    let total_ns = start.elapsed().as_nanos();
    let total_cpu = unsafe { process_time_ns() } - life_cpu;
    let total_write = wbytes() - write0;
    let after = allocated(dir);
    latencies.sort_unstable();
    let q = |pct: usize| {
        if latencies.is_empty() {
            0
        } else {
            latencies[(latencies.len() * pct).div_ceil(1000) - 1]
        }
    };
    println!(
        "{setup_ns},{work_ns},{work_cpu},{work_write},{before},{rss},{pss},{close_ns},{reopen_ns},{verify_ns},{maintenance_ns},{clean_reopen_ns},{total_ns},{total_cpu},{total_write},{after},{},{},{},{}",
        latencies.len(),
        q(950),
        q(990),
        q(999)
    );
}
