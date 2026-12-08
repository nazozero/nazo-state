use nazo_state::{FixedClock, PersistentStore};
use std::time::{Duration, Instant};
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let size = a[2].parse::<usize>().unwrap();
    let count = a[3].parse::<usize>().unwrap();
    let key_count = 16;
    let clock = FixedClock::new();
    let anchor = clock.to_instant(std::time::UNIX_EPOCH + Duration::from_secs(4_102_444_800)).unwrap();
    let db =
        PersistentStore::<false>::open_with_shards_and_clock(&a[1], 8, clock).unwrap().with_compact_wal();
    let keys = (0..key_count)
        .map(|i| format!("key-{i}"))
        .collect::<Vec<_>>();
    let refs = keys.iter().map(|k| k.as_bytes()).collect::<Vec<_>>();
    for k in &refs {
        db.put(k, &vec![0xAB; size], None).unwrap();
    }
    #[repr(C)]
    struct Timespec { seconds: std::ffi::c_long, nanos: std::ffi::c_long }
    unsafe extern "C" {
        fn clock_gettime(id: std::ffi::c_int, out: *mut Timespec) -> std::ffi::c_int;
    }
    let cpu = || {
        let mut ts = Timespec { seconds: 0, nanos: 0 };
        // Linux CLOCK_THREAD_CPUTIME_ID includes the running slice up to this call.
        assert_eq!(unsafe { clock_gettime(3, &mut ts) }, 0);
        ts.seconds as u64 * 1_000_000_000 + ts.nanos as u64
    };
    let initial = std::fs::metadata(std::path::Path::new(&a[1]).join("state.wal")).unwrap().len();
    let before = cpu();
    let mut lat = Vec::new();
    let start = Instant::now();
    for g in 0..count / key_count {
        let stamp = (a.get(4).map(String::as_str) != Some("alternate") || g % 2 == 0).then(|| anchor - Duration::from_millis(g as u64));
        let t = Instant::now();
        db.ordered_batch(&refs, |b| {
            for i in 0..key_count {
                b.expire(i, stamp)?;
                b.finish_command()?;
            }
            Ok(())
        })
        .unwrap();
        lat.push(t.elapsed().as_nanos());
    }
    let through = count as f64 / start.elapsed().as_secs_f64();
    let used = (cpu() - before) as f64 / count as f64;
    lat.sort();
    let rss = std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find(|x| x.starts_with("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let path = std::path::Path::new(&a[1]).join("state.wal");
    let written = std::fs::metadata(path).unwrap().len() - initial;
    drop(db);
    let reopened = PersistentStore::<false>::open_with_shards(&a[1], 8).unwrap();
    for k in &refs { assert!(reopened.read(k, |v| v.is_some_and(|v| v.len() == size && v.iter().all(|b| *b == 0xab))).unwrap()); }
    println!(
        "{through:.1} {used:.1} {} {rss} {written}",
        lat[(lat.len() * 99 - 1) / 100] / 1000
    );
}
