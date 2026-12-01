use kevy_embedded::{AppendFsync, Config, Store};
use nazo_state::{Change, DurableStore};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Key = [u8; 8];
const SHARDS: usize = 16;
const FINAL: u64 = 0xf055;
fn wall_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}
fn key(i: usize) -> Key { (i as u64).to_be_bytes() }
fn value(i: usize, version: u64) -> Vec<u8> {
    let mut out = vec![0u8; 64];
    for (j, chunk) in out.chunks_exact_mut(8).enumerate() {
        let n = (i as u64).wrapping_mul(0x9e3779b97f4a7c15)
            ^ version.rotate_left(j as u32 + 1) ^ (j as u64).wrapping_mul(0xbf58476d1ce4e5b9);
        chunk.copy_from_slice(&n.to_be_bytes());
    }
    out
}
enum Engine { Nazo(DurableStore<Key, Vec<u8>>), Kevy(Store) }
impl Engine {
    fn open(name: &str, path: &Path) -> Result<Self> {
        match name {
            "nazo" => Ok(Self::Nazo(DurableStore::open_with_shards(path, SHARDS)?)),
            "kevy" => {
                let store = Store::open(Config::default().with_shards(SHARDS)
                    .with_ttl_reaper_manual().with_persist(path)
                    .with_appendfsync(AppendFsync::Always))?;
                let r = store.open_report();
                if r.corrupt || r.dropped_bytes != 0 { return Err("incomplete AOF".into()); }
                Ok(Self::Kevy(store))
            }
            _ => Err("expected nazo or kevy".into()),
        }
    }
    fn put(&self, i: usize, version: u64, deadline_ms: Option<u64>) -> Result<()> {
        let k = key(i);
        let v = value(i, version);
        let ttl = deadline_ms.map(|t| t.checked_sub(wall_ms()).filter(|r| *r > 0)
            .map(Duration::from_millis).ok_or("fixture TTL already due")).transpose()?;
        match (self, ttl) {
            (Self::Nazo(s), None) => { s.insert(k, v)?; }
            (Self::Nazo(s), Some(t)) => { s.insert_until(k, v, Instant::now() + t)?; }
            (Self::Kevy(s), None) => { assert!(s.set(&k, &v)?); }
            (Self::Kevy(s), Some(t)) => { assert!(s.set_with_ttl(&k, &v, t)?); }
        }
        Ok(())
    }
    fn delete(&self, i: usize) -> Result<()> {
        match self {
            Self::Nazo(s) => assert!(s.remove(key(i))?.is_some()),
            Self::Kevy(s) => assert!(s.getdel(&key(i))?.is_some()),
        }
        Ok(())
    }
    fn compact(&self) -> Result<()> {
        match self {
            Self::Nazo(s) => s.checkpoint()?,
            Self::Kevy(s) => { assert!(s.rewrite_aof()?.is_some()); }
        }
        Ok(())
    }
    fn get(&self, i: usize) -> Result<Option<Vec<u8>>> {
        Ok(match self {
            Self::Nazo(s) => s.read(&key(i), |v| v.cloned())?,
            Self::Kevy(s) => s.get(&key(i))?,
        })
    }
    fn ttl_ms(&self, i: usize) -> Result<i64> {
        Ok(match self {
            Self::Nazo(s) => s.update(key(i), |entry| {
                let t = entry.map_or(-2, |v| v.expires_at.map_or(-1, |d|
                    d.saturating_duration_since(Instant::now()).as_millis() as i64));
                (Change::Keep, t)
            })?,
            Self::Kevy(s) => s.ttl_ms(&key(i)),
        })
    }
}
fn emit(v: Value) -> Result<()> {
    println!("{v}");
    io::stdout().flush()?;
    Ok(())
}
fn bytes_in(path: &Path) -> Result<u64> {
    let mut bytes = 0;
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if meta.is_dir() { bytes += bytes_in(&entry.path())?; }
        else if meta.is_file() { bytes += meta.len(); }
    }
    Ok(bytes)
}
fn seed(s: &Engine, path: &Path, n: usize, history: usize, compact: bool) -> Result<()> {
    for i in 0..n { s.put(i, FINAL, None)?; }
    for r in 0..history {
        for i in 0..n/8 { s.put(i, r as u64, None)?; }
    }
    // Both histories install the same terminal values with the same calls.
    for i in 0..n/8 { s.put(i, FINAL, None)?; }
    for i in (6..n).step_by(8) { s.delete(i)?; }
    let short = wall_ms() + 1000;
    let long = short + 300_000;
    for i in 0..n {
        match i % 8 {
            4 => s.put(i, FINAL, Some(short))?,
            5 => s.put(i, FINAL, Some(long))?,
            _ => {}
        }
    }
    let pre_bytes = bytes_in(path)?;
    let begin = Instant::now();
    if compact { s.compact()?; }
    let compact_ns = if compact { begin.elapsed().as_nanos() } else { 0 };
    let bytes = bytes_in(path)?;
    if short < wall_ms() + 50 { return Err("expiry occurred before process kill".into()); }
    emit(json!({"ack":"complete","short_ms":short,"long_ms":long,"pre_bytes":pre_bytes,
        "bytes":bytes,"compact_ns":compact_ns,"history_puts":history*(n/8)}))?;
    // No destructor or graceful shutdown before parent SIGKILL.
    loop { std::thread::park(); }
}
fn serve(s: &Engine, n: usize, long: u64, open_ns: u128) -> Result<()> {
    let begin = Instant::now();
    for i in 0..n {
        let expected = match i%8 { 4|6 => None, _ => Some(value(i, FINAL)) };
        if s.get(i)? != expected { return Err(format!("oracle value mismatch, key {i}").into()); }
        let before = wall_ms() as i64;
        let ttl = s.ttl_ms(i)?;
        let after = wall_ms() as i64;
        let good = match i%8 {
            4|6 => ttl == -2,
            5 => ttl > 0 && ttl >= long as i64 - after - 3 && ttl <= long as i64 - before + 3,
            _ => ttl == -1,
        };
        if !good { return Err(format!("oracle TTL mismatch, key {i} ttl {ttl}").into()); }
    }
    if s.get(n)?.is_some() { return Err("unexpected negative-control key".into()); }
    let oracle_ns = begin.elapsed().as_nanos();
    // An external service request is already in the pipe; dispatch only after certification.
    let mut command = String::new();
    io::stdin().lock().read_line(&mut command)?;
    let i: usize = command.strip_prefix("GET ").ok_or("bad request")?.trim().parse()?;
    let begin = Instant::now();
    let actual = s.get(i)?.ok_or("service key missing")?;
    let first_get_ns = begin.elapsed().as_nanos();
    emit(json!({"reply":actual,"open_ns":open_ns,"oracle_ns":oracle_ns,"first_get_ns":first_get_ns,
        "verified_keys":n,"checked_absent":n/4 + 1,"checked_live":n*3/4,"checked_live_ttl":n/8}))?;
    // Keep process alive until parent sampled RSS/PSS, after the end-to-end clock stopped.
    command.clear();
    io::stdin().lock().read_line(&mut command)?;
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len()!=8 { return Err("seed|serve engine dir keys history compact long_ms".into()); }
    let path=Path::new(&args[3]); let n:usize=args[4].parse()?;
    if n<8 || !n.is_multiple_of(8) { return Err("keys must be >=8 and multiple of 8".into()); }
    let begin=Instant::now();
    let s=Engine::open(&args[2], path)?;
    let open_ns=begin.elapsed().as_nanos();
    match args[1].as_str() {
        "seed" => seed(&s,path,n,args[5].parse()?,args[6].parse()?),
        "serve" => serve(&s,n,args[7].parse()?,open_ns),
        _ => Err("bad mode".into()),
    }
}
