//! Linux public-API field mutation probe. Use --cfg count_alloc in a separate diagnostic build.
#![allow(unexpected_cfgs)]
use nazo_state::{PersistentStore, TypedStore};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{env, fs, io};

#[cfg(count_alloc)]
mod counts {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    struct Count;
    #[global_allocator]
    static ALLOCATOR: Count = Count;
    static ALLOCS: AtomicU64 = AtomicU64::new(0);
    static REALLOCS: AtomicU64 = AtomicU64::new(0);
    static BYTES: AtomicU64 = AtomicU64::new(0);

    unsafe impl GlobalAlloc for Count {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            ALLOCS.fetch_add(1, Relaxed);
            BYTES.fetch_add(layout.size() as u64, Relaxed);
            unsafe { System.alloc(layout) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            unsafe { System.dealloc(ptr, layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            REALLOCS.fetch_add(1, Relaxed);
            BYTES.fetch_add(size as u64, Relaxed);
            unsafe { System.realloc(ptr, layout, size) }
        }
    }

    pub fn sample() -> [u64; 3] {
        [ALLOCS.load(Relaxed), REALLOCS.load(Relaxed), BYTES.load(Relaxed)]
    }
}

#[cfg(not(count_alloc))]
mod counts {
    pub fn sample() -> [u64; 3] {
        [0; 3]
    }
}

#[repr(C)]
struct Timespec {
    seconds: i64,
    nanoseconds: i64,
}
unsafe extern "C" {
    fn clock_gettime(clock: i32, stamp: *mut Timespec) -> i32;
}
fn thread_cpu_ns() -> u64 {
    let mut stamp = Timespec { seconds: 0, nanoseconds: 0 };
    // Linux CLOCK_THREAD_CPUTIME_ID.
    assert_eq!(unsafe { clock_gettime(3, &mut stamp) }, 0);
    stamp.seconds as u64 * 1_000_000_000 + stamp.nanoseconds as u64
}

fn run<const SYNC: bool>(path: &str, size: usize, count: usize, ttl: bool) -> io::Result<()> {
    let db = Arc::new(PersistentStore::<SYNC>::open_with_shards(path, 4)?);
    let rows = TypedStore::<[u8], [u8], _>::from_bytes(db.clone());
    let key = &b"field-key"[..];
    let offset = size / 2;
    let mut expected = vec![0x3c; size];
    let deadline = ttl.then(|| Instant::now() + Duration::from_secs(3600));
    db.put(key, &expected, deadline)?;
    let mut latency = Vec::with_capacity(count);
    let before = counts::sample();
    let cpu_start = thread_cpu_ns();
    let start = Instant::now();
    for index in 0..count {
        let value = (index as u64).to_le_bytes();
        let call = Instant::now();
        assert!(rows.update_field(key, offset, |field| {
            *field = value;
            Ok(())
        })?);
        latency.push(call.elapsed().as_nanos() as u64);
    }
    let wall = start.elapsed().as_nanos();
    let cpu = thread_cpu_ns() - cpu_start;
    let after = counts::sample();
    let [alloc, realloc, bytes] = std::array::from_fn(|i| after[i] - before[i]);
    latency.sort_unstable();
    let p99 = latency[(count * 99).div_ceil(100) - 1];
    expected[offset..offset + 8].copy_from_slice(&((count - 1) as u64).to_le_bytes());
    rows.read(key, |v| assert_eq!(v, Some(expected.as_slice())))?;
    drop(rows);
    drop(db);
    let reopened = PersistentStore::<SYNC>::open_with_shards(path, 4)?;
    reopened.read(key, |v| assert_eq!(v, Some(expected.as_slice())))?;
    assert_eq!(reopened.ttl(key)?.flatten().is_some(), ttl);
    let mut wal = 0u64;
    for item in fs::read_dir(path)? {
        wal += item?.metadata()?.len();
    }
    println!("{wall},{cpu},{p99},{alloc},{realloc},{bytes},{wal}");
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    let size = args[3].parse().unwrap();
    let count = args[4].parse().unwrap();
    let ttl = args[5] == "1";
    match args[2].as_str() {
        "write" => run::<false>(&args[1], size, count, ttl),
        "sync" => run::<true>(&args[1], size, count, ttl),
        _ => panic!("expected write or sync"),
    }
}
