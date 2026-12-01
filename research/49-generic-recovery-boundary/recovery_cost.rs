use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{cell::Cell, fs, io, path::Path, time::Instant};

const KEYS: u64 = 8_192;
const HOT: u64 = 1_024;
const ROUNDS: u64 = 16;
const WIDTH: usize = 32;
type Db = DurableStore<u64, Value>;

thread_local! {
    static DECODED: Cell<u64> = const { Cell::new(0) };
    static DROPPED: Cell<u64> = const { Cell::new(0) };
}
struct Value(Vec<u8>);
impl Serialize for Value {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}
impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let data = Vec::<u8>::deserialize(d)?;
        DECODED.set(DECODED.get() + 1);
        Ok(Self(data))
    }
}
impl Drop for Value {
    fn drop(&mut self) {
        DROPPED.set(DROPPED.get() + 1);
    }
}

#[repr(C)]
struct Timespec { sec: i64, nsec: i64 }
unsafe extern "C" { fn clock_gettime(id: i32, result: *mut Timespec) -> i32; }
fn cpu() -> u64 {
    let mut result = Timespec { sec: 0, nsec: 0 };
    // Linux x86_64, CLOCK_PROCESS_CPUTIME_ID.
    assert_eq!(unsafe { clock_gettime(2, &mut result) }, 0);
    (result.sec as u64) * 1_000_000_000 + result.nsec as u64
}
fn write_set(db: &Db, keys: u64, generation: u64) -> io::Result<()> {
    for first in (0..keys).step_by(32) {
        let ks = std::array::from_fn::<_, 32, _>(|i| first + i as u64);
        db.transaction(ks, |_| {
            (ks.map(|k| Change::set(Value(vec![((k + generation) % 251) as u8; WIDTH]))), ())
        })?;
    }
    Ok(())
}
fn seed(root: &Path) -> io::Result<()> {
    fs::create_dir(root)?;
    let compact = root.join("compact");
    let raw = root.join("history");
    let db = Db::open_with_shards(&compact, 16)?;
    let start = Instant::now();
    let initial_cpu = cpu();
    write_set(&db, KEYS, 0)?;
    for generation in 1..=ROUNDS {
        write_set(&db, HOT, generation)?;
    }
    let write_wall = start.elapsed().as_nanos();
    let write_cpu = cpu() - initial_cpu;
    fs::create_dir(&raw)?;
    // Experiment-only file copy. This is outside both production timers.
    fs::copy(compact.join("state.wal"), raw.join("state.wal"))?;
    let initial_cpu = cpu();
    let start = Instant::now();
    db.checkpoint()?;
    let checkpoint_wall = start.elapsed().as_nanos();
    let checkpoint_cpu = cpu() - initial_cpu;
    println!("write_wall_ns={write_wall} write_cpu_ns={write_cpu} checkpoint_wall_ns={checkpoint_wall} checkpoint_cpu_ns={checkpoint_cpu}");
    Ok(())
}
fn ready() {
    use std::io::Write;
    println!("ready");
    io::stdout().flush().unwrap();
    let mut signal = String::new();
    io::stdin().read_line(&mut signal).unwrap();
}
fn read_run(path: &Path, account: bool) -> io::Result<()> {
    if account { ready(); }
    let start_cpu = cpu();
    let start = Instant::now();
    let db = Db::open_with_shards(path, 16)?;
    let open_wall = start.elapsed().as_nanos();
    assert!(db.read(&0, |v| v.is_some_and(|v| v.0 == [ROUNDS as u8; WIDTH]))?);
    let first_wall = start.elapsed().as_nanos();
    let first_cpu = cpu() - start_cpu;
    let live_drops = DROPPED.get();
    if account { ready(); }
    let verify_cpu = cpu();
    let verify_clock = Instant::now();
    assert_eq!(db.resident_len()?, KEYS as usize);
    for k in 0..KEYS {
        let expected = ((k + if k < HOT { ROUNDS } else { 0 }) % 251) as u8;
        assert!(db.read(&k, |v| v.is_some_and(|v| v.0 == [expected; WIDTH]))?);
    }
    let verify_wall = verify_clock.elapsed().as_nanos();
    let verified_cpu = cpu() - verify_cpu;
    let drop_cpu = cpu();
    let drop_clock = Instant::now();
    drop(db);
    let drop_wall = drop_clock.elapsed().as_nanos();
    let released_cpu = cpu() - drop_cpu;
    assert_eq!(DECODED.get(), DROPPED.get());
    println!("open_ns={open_wall} first_wall_ns={first_wall} first_cpu_ns={first_cpu} verify_wall_ns={verify_wall} verify_cpu_ns={verified_cpu} drop_wall_ns={drop_wall} drop_cpu_ns={released_cpu} decoded={} dropped_before_first={} dropped_total={}", DECODED.get(), live_drops, DROPPED.get());
    if account { ready(); }
    Ok(())
}
fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    let path = Path::new(&args[2]);
    match args[1].to_str().unwrap() {
        "seed" => seed(path),
        "timed" => read_run(path, false),
        "account" => read_run(path, true),
        _ => panic!("seed, timed or account expected")
    }
}
