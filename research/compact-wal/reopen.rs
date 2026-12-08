use nazo_state::{Change, FixedClock, WriteStore};
use std::{
    env,
    fs::File,
    io::{self, Write},
    time::{Instant, SystemTime},
};
#[repr(C)]
struct Timespec {
    sec: i64,
    ns: i64,
}
unsafe extern "C" {
    fn clock_gettime(clock: i32, stamp: *mut Timespec) -> i32;
}
fn cpu() -> u64 {
    let mut t = Timespec { sec: 0, ns: 0 };
    assert_eq!(unsafe { clock_gettime(3, &mut t) }, 0);
    t.sec as u64 * 1_000_000_000 + t.ns as u64
}
fn main() -> io::Result<()> {
    let a: Vec<_> = env::args().collect();
    let clock = FixedClock::new();
    let start = Instant::now();
    let cost = cpu();
    let db = WriteStore::open_with_shards_and_clock(&a[1], 64, clock)?;
    let cost = cpu() - cost;
    let wall = start.elapsed().as_nanos();
    let st = std::fs::read_to_string("/proc/self/status")?;
    let peak = st
        .lines()
        .find(|x| x.starts_with("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap();
    let mut out = io::BufWriter::new(File::create(&a[3])?);
    let mut rows = 0;
    for i in 0..a[2].parse::<u32>().unwrap() {
        let key = i.to_be_bytes();
        let row = db.update(key, |r| {
            (Change::Keep, r.map(|r| (r.value.to_vec(), r.expires_at)))
        })?;
        if let Some((v, d)) = row {
            out.write_all(&4_u32.to_le_bytes())?;
            out.write_all(&(v.len() as u64).to_le_bytes())?;
            let d = d.map_or(0, |at| {
                clock
                    .to_wall(at)
                    .unwrap()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_secs()
            });
            out.write_all(&d.to_le_bytes())?;
            out.write_all(&key)?;
            out.write_all(&v)?;
            rows += 1;
        }
    }
    out.flush()?;
    println!("{rows},{wall},{cost},{peak}");
    Ok(())
}
