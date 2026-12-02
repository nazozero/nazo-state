use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::{DeserializeOwned, Visitor}};
use std::{env, fs, io::{self, Write}, path::Path, sync::{Arc, Barrier}, thread, time::Instant};

// Explicit schema opt-in for known byte values. Owned native storage on both paths.
struct Bulk(Vec<u8>);
impl Serialize for Bulk {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(&self.0)
    }
}
struct BytesVisitor;
impl<'de> Visitor<'de> for BytesVisitor {
    type Value = Bulk;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("bytes") }
    fn visit_bytes<E>(self, bytes: &[u8]) -> Result<Bulk, E> { Ok(Bulk(bytes.to_vec())) }
}
impl<'de> Deserialize<'de> for Bulk {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_bytes(BytesVisitor)
    }
}
trait Value: Send + Sync + Serialize + DeserializeOwned + 'static {
    fn owned(b: &[u8]) -> Self;
    fn bytes(&self) -> &[u8];
}
impl Value for Vec<u8> {
    fn owned(b: &[u8]) -> Self { b.to_vec() }
    fn bytes(&self) -> &[u8] { self }
}
impl Value for Bulk {
    fn owned(b: &[u8]) -> Self { Bulk(b.to_vec()) }
    fn bytes(&self) -> &[u8] { &self.0 }
}
#[repr(C)]
struct Time { sec: i64, ns: i64 }
unsafe extern "C" { fn clock_gettime(id: i32, t: *mut Time) -> i32; }
fn cpu() -> u64 {
    let mut t = Time { sec: 0, ns: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    (t.sec * 1_000_000_000 + t.ns) as u64
}
fn mem(path: &str, field: &str) -> u64 {
    let raw = fs::read_to_string(path).unwrap();
    raw.lines().find_map(|s| s.strip_prefix(field)).unwrap().split_whitespace().next().unwrap().parse().unwrap()
}
fn io_stats() -> [u64; 3] {
    ["syscw:", "wchar:", "write_bytes:"].map(|k| mem("/proc/self/io", k))
}
fn key(seq: usize, tid: usize, lanes: usize) -> u64 { ((seq % (64 / lanes)) * lanes + tid) as u64 }
fn quant(v: &[u64], p: usize) -> u64 { v[(v.len() * p).div_ceil(1000) - 1] }
fn run<V: Value>(args: &[String]) -> io::Result<()> {
    let path = Path::new(&args[3]);
    let file = path.join("state.wal");
    let mode = args[1].as_str();
    let open = Instant::now();
    let oc = cpu();
    let store = DurableStore::<u64,V>::open(path)?;
    let first = store.read(&0, |v| v.and_then(|v| v.bytes().first().copied()))?;
    let open_ns = open.elapsed().as_nanos();
    let open_cpu = cpu() - oc;
    let hwm = mem("/proc/self/status", "VmHWM:");
    let pss = mem("/proc/self/smaps_rollup", "Pss:");
    if mode == "show" {
        let mut state = Vec::new();
        for k in 0..3 { state.push(store.read(&k, |v| v.map(|v| v.bytes().to_vec()))?); }
        println!("{state:?}"); return Ok(());
    }
    if mode == "ackwait" {
        store.transaction([0, 1], |_| ([Change::set(V::owned(&[17])), Change::set(V::owned(&[34]))], ()))?;
        println!("ACK"); io::stdout().flush()?; thread::park(); return Ok(());
    }
    if mode == "fault" {
        let r = store.transaction([0,1], |_| ([Change::set(V::owned(&[17])),Change::set(V::owned(&[34]))],()));
        assert!(r.is_err()); assert!(store.insert(2,V::owned(&[51])).is_err());
        assert!(store.read(&0, |_| ()).is_err()); println!("ERR poisoned"); return Ok(());
    }
    if mode == "tx" {
        store.transaction([0, 1], |_| ([Change::set(V::owned(&[17])), Change::set(V::owned(&[34]))], ()))?;
        store.transaction([1, 2], |_| ([Change::Delete, Change::set(V::owned(&[51]))], ()))?;
        return Ok(());
    }
    let width: usize = args[5].parse().unwrap();
    let n: usize = args[6].parse().unwrap();
    let lanes: usize = args[7].parse().unwrap();
    assert!(n % 64 == 0 && [1,4].contains(&lanes));
    let corpus = &fs::read(&args[4])?[..n * width];
    if mode == "write" {
        let gate = Arc::new(Barrier::new(lanes + 1));
        let store = &store;
        let (wall, proc_cpu, ios, mut latency) = thread::scope(|scope| {
            let mut workers = Vec::new();
            for tid in 0..lanes {
                let gate = gate.clone();
                workers.push(scope.spawn(move || {
                    let mut latency = Vec::with_capacity(n/lanes);
                    gate.wait();
                    for seq in 0..n/lanes {
                        let i = seq * lanes + tid;
                        let start = Instant::now();
                        let old = store.insert(key(seq, tid, lanes), V::owned(&corpus[i*width..(i+1)*width])).unwrap();
                        drop(old);
                        latency.push(start.elapsed().as_nanos() as u64);
                    }
                    latency
                }));
            }
            let io0 = io_stats();
            let t = Instant::now(); let c = cpu(); gate.wait();
            let mut latency = Vec::with_capacity(n);
            for worker in workers { latency.extend(worker.join().unwrap()); }
            let elapsed = t.elapsed().as_nanos(); let used = cpu() - c;
            let io1 = io_stats(); (elapsed, used, std::array::from_fn::<u64,3,_>(|i|io1[i]-io0[i]),latency)
        });
        latency.sort_unstable();
        println!("write\t{wall}\t{proc_cpu}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",fs::metadata(file)?.len(),ios[0],ios[1],ios[2],quant(&latency,950),quant(&latency,990),quant(&latency,999),mem("/proc/self/status","VmHWM:"),mem("/proc/self/smaps_rollup","Pss:"));
    } else {
        assert_eq!(first, Some(corpus[(n-64)*width]));
        let verify = Instant::now();
        for i in n-64..n {
            let ok=store.read(&(i as u64 % 64), |v|v.is_some_and(|v|v.bytes()==&corpus[i*width..(i+1)*width]))?;
            assert!(ok);
        }
        let verify_ns = verify.elapsed().as_nanos();
        if mode == "recover" {
            println!("recover\t{open_ns}\t{open_cpu}\t{}\t{hwm}\t{pss}\t{verify_ns}",fs::metadata(file)?.len());
        } else {
            assert_eq!(mode, "checkpoint"); let t=Instant::now(); let c=cpu();
            store.checkpoint()?; let spent=t.elapsed().as_nanos();
            println!("checkpoint\t{spent}\t{}\t{}\t{}\t{}",cpu()-c,fs::metadata(file)?.len(),mem("/proc/self/status","VmHWM:"),mem("/proc/self/smaps_rollup","Pss:"));
        }
    }
    Ok(())
}
fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    match args[2].as_str() { "bulk" => run::<Bulk>(&args), "seq" => run::<Vec<u8>>(&args), _ => panic!("unknown type") }
}
