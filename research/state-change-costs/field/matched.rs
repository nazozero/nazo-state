//! Width-matched Linux measurement of one 8-byte edit to a 512 KiB Write record.
use nazo_state::{FixedClock, TypedStore, WriteStore};
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[repr(C)]
struct Timespec { sec: i64, ns: i64 }
unsafe extern "C" {
    fn clock_gettime(clock: i32, stamp: *mut Timespec) -> i32;
}
fn cpu() -> u64 {
    let mut stamp = Timespec { sec: 0, ns: 0 };
    assert_eq!(unsafe { clock_gettime(3, &mut stamp) }, 0);
    stamp.sec as u64 * 1_000_000_000 + stamp.ns as u64
}

fn counters() -> io::Result<Vec<i64>> {
    let stat = std::fs::read_to_string("/proc/self/stat")?;
    let values: Vec<_> = stat.rsplit_once(')').unwrap().1.split_whitespace().collect();
    // proc(5) fields 10/12. The suffix starts at field 3.
    let mut data = vec![values[7].parse().unwrap(), values[9].parse().unwrap()];
    let vm = std::fs::read_to_string("/proc/vmstat")?;
    for key in ["nr_dirty", "nr_writeback", "nr_dirtied", "nr_written"] {
        let n = vm.lines().find_map(|line| {
            let (name, value) = line.split_once(' ')?;
            (name == key).then(|| value.parse::<i64>().unwrap())
        }).unwrap();
        data.push(n);
    }
    Ok(data)
}
fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let dir = &args[1];
    let trace = &args[2];
    let nanos: u32 = args[3].parse().unwrap();
    let count: usize = args[4].parse().unwrap();
    let target = UNIX_EPOCH + Duration::new(2_100_000_000, nanos);
    let clock = FixedClock::new();
    let (db, at) = match args[5].as_str() {
        "fixed" => (WriteStore::open_with_shards_and_clock(dir, 4, clock)?,
                    Some(clock.to_instant(target).unwrap())),
        "normal" => (WriteStore::open_with_shards(dir, 4)?,
                     Some(Instant::now() + target.duration_since(SystemTime::now()).unwrap())),
        "permanent" => (WriteStore::open_with_shards(dir, 4)?, None),
        _ => panic!("expected fixed, normal or permanent"),
    };
    let db = Arc::new(db);
    let rows = TypedStore::<[u8], [u8], _>::from_bytes(db.clone());
    let key = &b"field-key"[..];
    let mut expected = vec![0x3c; 524288];
    let offset = expected.len() / 2;
    db.put(key, &expected, at)?;
    let mut samples = Vec::with_capacity(count);
    let before_counts = counters()?;
    let cpu_start = cpu();
    let start = Instant::now();
    for index in 0..count {
        let v = (index as u64).to_le_bytes();
        let call = Instant::now();
        let cost = cpu();
        assert!(rows.update_field(key, offset, |field| { *field = v; Ok(()) })?);
        let cpu_ns = cpu() - cost;
        samples.push((call.elapsed().as_nanos() as u64, cpu_ns));
    }
    let elapsed = start.elapsed().as_nanos();
    let cost = cpu() - cpu_start;
    let after_counts = counters()?;
    let mut out = BufWriter::new(File::create(trace)?);
    for &(wall, cost) in &samples {
        writeln!(out, "{wall},{cost}")?;
    }
    out.flush()?;
    expected[offset..offset + 8].copy_from_slice(&((count - 1) as u64).to_le_bytes());
    rows.read(key, |v| assert_eq!(v, Some(expected.as_slice())))?;
    drop(rows);
    drop(db);
    let check = WriteStore::open_with_shards(dir, 4)?;
    check.read(key, |v| assert_eq!(v, Some(expected.as_slice())))?;
    assert_eq!(check.ttl(key)?.flatten().is_some(), at.is_some());
    print!("{elapsed},{cost}");
    for n in before_counts.iter().chain(&after_counts) { print!(",{n}"); }
    println!();
    Ok(())
}
