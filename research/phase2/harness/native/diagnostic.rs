use kevy_embedded::{AppendFsync, Config, Store as Kevy};
use nazo_state::{Change, DurableStore, Store};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    borrow::Cow, collections::BTreeMap, fs, hint::black_box, path::Path, sync::{Barrier, atomic::{AtomicBool, Ordering}},
    thread, time::{Duration, Instant},
};

type Key = [u8; 16];
const TTL: Duration = Duration::from_secs(120);
fn key(i: usize) -> Key {
    let key = *b"typed20!";
    let mut full = [0; 16];
    full[..8].copy_from_slice(&key);
    full[8..].copy_from_slice(&(i as u64).to_be_bytes());
    full
}

trait Shape: Clone + Eq + Send + Sync + Serialize + DeserializeOwned + 'static {
    fn marker(&self) -> u64;
    fn encode(&self) -> Vec<u8> { postcard::to_stdvec(self).unwrap() }
    fn wire(&self) -> Cow<'_, [u8]> { Cow::Owned(self.encode()) }
    fn decode(raw: &[u8]) -> Self { postcard::from_bytes(raw).unwrap() }
    fn read_marker(raw: &[u8]) -> u64 { Self::decode(raw).marker() }
    fn number(&self) -> i64 { unreachable!() }
    fn from_number(_: i64) -> Self { unreachable!() }
}

fn bytes_marker(bytes: &[u8]) -> u64 {
    (bytes.len() as u64) ^ ((bytes[0] as u64) << 20) ^ ((bytes[bytes.len()-1] as u64) << 28)
}
impl Shape for Vec<u8> {
    fn marker(&self) -> u64 { bytes_marker(self) }
    fn wire(&self) -> Cow<'_, [u8]> { Cow::Borrowed(self) }
    fn decode(raw: &[u8]) -> Self { raw.to_vec() }
    fn read_marker(raw: &[u8]) -> u64 { bytes_marker(raw) }
}
impl Shape for String {
    fn marker(&self) -> u64 { bytes_marker(self.as_bytes()) }
    fn wire(&self) -> Cow<'_, [u8]> { Cow::Borrowed(self.as_str().as_bytes()) }
    fn decode(raw: &[u8]) -> Self { String::from_utf8(raw.to_vec()).unwrap() }
    fn read_marker(raw: &[u8]) -> u64 { bytes_marker(std::str::from_utf8(raw).unwrap().as_bytes()) }
}
impl Shape for i64 {
    fn marker(&self) -> u64 { *self as u64 }
    fn encode(&self) -> Vec<u8> { self.to_string().into_bytes() }
    fn decode(raw: &[u8]) -> Self { std::str::from_utf8(raw).unwrap().parse().unwrap() }
    fn number(&self) -> i64 { *self }
    fn from_number(n: i64) -> Self { n }
}

#[derive(Clone, Serialize, Deserialize, Eq, PartialEq)]
struct Record { revision: u64, user: String, consent: bool, labels: Vec<String>, counts: BTreeMap<String, i64> }
fn record(v: u8) -> Record {
    Record { revision: 100 + v as u64, user: format!("访客-{v}"), consent: v == 0,
        labels: vec!["汉字".to_owned(), "profile".to_owned()], counts: BTreeMap::from([("views".into(), v as i64), ("edits".into(), 18)]) }
}
impl Shape for Record {
    fn marker(&self) -> u64 {
        self.revision ^ bytes_marker(self.user.as_bytes()) ^ self.counts["views"] as u64 ^ self.labels.len() as u64
    }
}
#[derive(Clone, Serialize, Deserialize, Eq, PartialEq)]
enum Mixed { Number(i64), Text(String), Binary(Vec<u8>), List(Vec<i64>), Map(BTreeMap<String, i64>), Flag(bool), Record(Record) }
impl Shape for Mixed {
    fn marker(&self) -> u64 {
        match self {
            Self::Number(v) => v.marker(),
            Self::Text(v) => v.marker(),
            Self::Binary(v) => v.marker(),
            Self::List(v) => v[0] as u64 ^ (v.len() as u64) << 24,
            Self::Map(v) => v["count"] as u64 ^ (v.len() as u64) << 26,
            Self::Flag(v) => *v as u64,
            Self::Record(v) => v.marker(),
        }
    }
}
fn text(v: u8) -> String { format!("{v}数据库-embedded-🚀-{}", "abcdef".repeat(7)) }
fn binary(size: usize, v: u8) -> Vec<u8> { (0..size).map(|i| ((i * 37 + v as usize) % 256) as u8).collect() }

enum Engine<T: Shape> { Memory(Store<Key, T>), Sync(DurableStore<Key, T>), Kevy(Kevy) }
impl<T: Shape> Engine<T> {
    fn open(c: &Case) -> Self {
        if c.kevy {
            let cfg = Config::default().with_shards(c.shards).with_ttl_reaper_manual();
            let cfg = if c.sync { cfg.with_persist(&c.dir).with_appendfsync(AppendFsync::Always) } else { cfg };
            Self::Kevy(Kevy::open(cfg).unwrap())
        } else if c.sync {
            Self::Sync(DurableStore::open_with_shards(&c.dir, c.shards).unwrap())
        } else {
            Self::Memory(Store::with_shards(c.keys, c.shards))
        }
    }
    fn observe(&self, k: &Key) -> Option<u64> {
        match self {
            Self::Memory(s) => s.read(k, |v| v.map(T::marker)),
            Self::Sync(s) => s.read(k, |v| v.map(T::marker)).unwrap(),
            Self::Kevy(s) => s.get_with(k, |v| v.map(T::read_marker)).unwrap(),
        }
    }
    fn check(&self, k: &Key, expected: Option<&T>) {
        match self {
            Self::Memory(s) => s.read(k, |v| assert!(v == expected, "value mismatch for {k:?}")),
            Self::Sync(s) => s.read(k, |v| assert!(v == expected, "value mismatch for {k:?}")).unwrap(),
            Self::Kevy(s) => s.get_with(k, |v| assert!(v.map(T::decode).as_ref() == expected, "value mismatch for {k:?}")).unwrap(),
        }
    }
    fn put(&self, k: Key, v: &T) {
        match self {
            Self::Memory(s) => drop(s.insert(k, v.clone())),
            Self::Sync(s) => drop(s.insert(k, v.clone()).unwrap()),
            Self::Kevy(s) => { s.set(&k, &v.wire()).unwrap(); }
        }
    }
    fn insert(&self, k: Key, v: &T) -> bool {
        match self {
            Self::Memory(s) => s.insert_if_absent(k, v.clone(), None),
            Self::Sync(s) => s.insert_if_absent(k, v.clone(), None).unwrap(),
            Self::Kevy(s) => s.setnx(&k, &v.wire()).unwrap(),
        }
    }
    fn remove(&self, k: Key, take: bool) -> Option<u64> {
        match self {
            Self::Memory(s) => s.remove(&k).map(|v| if take { v.marker() } else { 1 }),
            Self::Sync(s) => s.remove(k).unwrap().map(|v| if take { v.marker() } else { 1 }),
            Self::Kevy(s) if take => s.getdel(&k).unwrap().as_deref().map(T::read_marker),
            Self::Kevy(s) => (s.del(&[&k]).unwrap() == 1).then_some(1),
        }
    }
    fn exists(&self, k: &Key) -> bool {
        match self {
            Self::Memory(s) => s.read(k, |v| v.is_some()),
            Self::Sync(s) => s.read(k, |v| v.is_some()).unwrap(),
            Self::Kevy(s) => s.exists(&[k]).unwrap() == 1,
        }
    }
    fn expire(&self, k: &Key, v: &T, ttl: Duration) {
        match self {
            Self::Memory(s) => drop(s.insert_until(*k, v.clone(), Instant::now()+ttl)),
            Self::Sync(s) => drop(s.insert_until(*k, v.clone(), Instant::now()+ttl).unwrap()),
            Self::Kevy(s) => { s.set_with_ttl(k, &v.wire(), ttl).unwrap(); }
        }
    }
    fn renew(&self, k: &Key, ttl: Option<Duration>) -> bool {
        match self {
            Self::Memory(s) => s.set_expiration(k, ttl.map(|duration| Instant::now()+duration)),
            Self::Sync(s) => s.set_expiration(k, ttl.map(|duration| Instant::now()+duration)).unwrap(),
            Self::Kevy(s) => match ttl { Some(t) => s.expire(k, t), None => s.persist(k) }.unwrap(),
        }
    }
    fn ttl(&self, k: &Key) -> bool {
        match self {
            Self::Memory(s) => s.update(*k, |x| (Change::Keep, x.unwrap().expires_at.is_some())),
            Self::Sync(s) => s.update(*k, |x| (Change::Keep, x.unwrap().expires_at.is_some())).unwrap(),
            Self::Kevy(s) => s.ttl_ms(k) >= 0,
        }
    }
    fn increment(&self, k: Key) -> i64 {
        fn step<T: Shape>(entry: Option<nazo_state::EntryRef<'_, T>>) -> (Change<T>, i64) {
            let n = entry.unwrap().value.number() + 1;
            (Change::set(T::from_number(n)), n)
        }
        match self {
            Self::Memory(s) => s.update(k, step),
            Self::Sync(s) => s.update(k, step).unwrap(),
            Self::Kevy(s) => s.incr(&k).unwrap(),
        }
    }
    fn multi8(&self, keys: &[Key; 8], shards: usize) -> u64 {
        let measure = |values: &[Option<&T>]| values.iter().map(|v| v.unwrap().marker()).fold(0, u64::wrapping_add);
        let refs = keys.each_ref();
        match self {
            Self::Memory(s) => s.read_many_dyn(&refs, measure).unwrap(),
            Self::Sync(s) => s.read_many_dyn(&refs, measure).unwrap(),
            // All-eight snapshot includes global locking through the public API.
            Self::Kevy(s) if shards == 1 => s.atomic(|tx| {
                let mut sum = 0u64;
                for k in keys { sum = sum.wrapping_add(T::read_marker(&tx.get(k)?.unwrap())); }
                Ok(sum)
            }).unwrap(),
            Self::Kevy(s) => s.atomic_all_shards(|tx| {
                let mut sum = 0u64;
                for k in keys { sum = sum.wrapping_add(T::read_marker(&tx.get(k)?.unwrap())); }
                Ok(sum)
            }).unwrap(),
        }
    }
    fn write2(&self, a: Key, b: Key, v0: &T, v1: &T, shards: usize) {
        match self {
            Self::Memory(s) => s.replace_many_owned(vec![(a,v0.clone()),(b,v1.clone())]).unwrap(),
            Self::Sync(s) => s.replace_many_owned(vec![(a,v0.clone()),(b,v1.clone())]).unwrap(),
            Self::Kevy(s) if shards == 1 => s.mset(&[(&a,&v0.wire()),(&b,&v1.wire())]).unwrap(),
            Self::Kevy(s) => s.atomic_all_shards(|tx| {
                tx.set(&a, &v0.wire()); tx.set(&b, &v1.wire()); Ok(())
            }).unwrap(),
        }
    }
    fn sweep(&self, shards: usize) {
        match self {
            Self::Memory(s) => { s.sweep(shards); }
            Self::Sync(s) => { s.sweep(shards).unwrap(); }
            Self::Kevy(s) => { s.tick(); s.for_each_shard(|shard| drop(shard.take_expired_keys())); }
        }
    }
}

struct Case {
    kevy: bool, sync: bool, timed: bool, shape: String, work: String,
    callers: usize, keys: usize, ops: usize, shards: usize, seed: u64,
    dir: String, cpus: Vec<usize>,
}
fn arg<T: std::str::FromStr>(it: &mut impl Iterator<Item=String>) -> T { it.next().unwrap().parse().ok().unwrap() }
impl Case {
    fn parse() -> Self {
        let mut a = std::env::args().skip(1);
        Self { kevy: arg::<String>(&mut a) == "kevy", sync: arg::<String>(&mut a) == "sync", timed: arg::<String>(&mut a) == "latency",
            shape: arg(&mut a), work: arg(&mut a), callers: arg(&mut a), keys: arg(&mut a), ops: arg(&mut a),
            shards: arg(&mut a), seed: arg(&mut a), dir: arg(&mut a),
            cpus: arg::<String>(&mut a).split(',').map(|x| x.parse().unwrap()).collect() }
    }
}
fn pin(cpu: usize) {
    unsafe {
        let mut mask: libc::cpu_set_t = std::mem::zeroed();
        libc::CPU_SET(cpu, &mut mask);
        assert_eq!(libc::sched_setaffinity(0, std::mem::size_of_val(&mask), &mask), 0);
    }
}
fn cpu_ns() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    assert_eq!(unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut ts) }, 0);
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}
fn memory() -> (u64, u64) {
    let data = fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let read = |key: &str| data.lines().find_map(|line| line.strip_prefix(key)).unwrap().split_whitespace().next().unwrap().parse().unwrap();
    (read("Rss:"), read("Pss:"))
}
fn next(x: &mut u64) -> u64 { *x ^= *x << 13; *x ^= *x >> 7; *x ^= *x << 17; *x }
fn step(c: &Case, tid: usize, i: usize, state: &mut u64) -> (usize, usize, u64) {
    let r=next(state);
    let span=c.keys/c.callers;
    let slot=match c.work.as_str() {
        "insert" | "delete" | "take" => i,
        "hot" | "counter-hot" => 0,
        "multi8" => (r as usize % (span/8))*8,
        "write2" => (r as usize % (span/2))*2,
        _ => r as usize % span,
    };
    let id = if matches!(c.work.as_str(),"hot"|"counter-hot") {0} else {tid*span+slot};
    (id, (r >> 19 & 1) as usize, r >> 39)
}
fn seed(c: &Case, tid: usize) -> u64 { c.seed.wrapping_add((tid as u64+1)*17_387) }
fn run<T: Shape>(c: &Case, samples: &[[T;2]]) {
    let input = |id: usize, version: usize| &samples[id%samples.len()][version];
    let engine=Engine::<T>::open(c);
    if c.work!="insert" {
        if std::env::var_os("PHASE2_WORKER_SEED").is_some() {
            thread::scope(|scope| {
                for tid in 0..c.callers {
                    let (engine,input)=(&engine,&input);
                    scope.spawn(move || {
                        pin(c.cpus[tid]);
                        for id in tid*c.keys/c.callers..(tid+1)*c.keys/c.callers { engine.put(key(id),input(id,0)); }
                    });
                }
            });
        } else { for id in 0..c.keys { engine.put(key(id),input(id,0)); } }
    }
    if c.work=="sweep" {
        for id in 0..c.keys { engine.expire(&key(id),input(id,0),Duration::from_millis(200)); }
        thread::sleep(Duration::from_millis(250));
    }
    let ready=Barrier::new(c.callers+1);
    let start=Barrier::new(c.callers+1);
    let finish=Barrier::new(c.callers+1);
    let stop=AtomicBool::new(false);
    let mut max=memory();
    let mut hist=hdrhistogram::Histogram::<u64>::new(3).unwrap();
    let mut aps=vec![];
    let work_count=if c.work=="sweep" {1} else {c.ops};
    let (wall,cpu)=thread::scope(|scope| {
        let monitor=scope.spawn(|| {
            pin(c.cpus[c.callers]);
            let mut peak=(0,0);
            while !stop.load(Ordering::Acquire) {
                let sample=memory();
                peak=(peak.0.max(sample.0),peak.1.max(sample.1));
                thread::sleep(Duration::from_millis(12));
            }
            peak
        });
        let workers:Vec<_>=(0..c.callers).map(|tid| {
            let (ready,start,finish,engine)=(&ready,&start,&finish,&engine);
            scope.spawn(move || {
                pin(c.cpus[tid]);
                let mut hist=hdrhistogram::Histogram::<u64>::new(3).unwrap();
                let mut random=seed(c,tid);
                ready.wait();
                start.wait();
                let begin=Instant::now();
                for i in 0..work_count {
                    let (id,version,r)=step(c,tid,i,&mut random);
                    let k=key(id);
                    let t=c.timed.then(Instant::now);
                    match c.work.as_str() {
                        "read"|"hot" => { assert!(black_box(engine.observe(&k)).is_some()); }
                        "miss" => { assert!(black_box(engine.observe(&key(id+c.keys))).is_none()); }
                        "exists" => assert!(black_box(engine.exists(&k))),
                        "write" => engine.put(k,input(id,version)),
                        "insert" => assert!(engine.insert(k,input(id,version))),
                        "delete" => assert_eq!(engine.remove(k,false),Some(1)),
                        "take" => assert_eq!(engine.remove(k,true),Some(input(id,0).marker())),
                        "mixed80"|"mixed50" => {
                            if r%100 < if c.work=="mixed80" {80} else {50} {
                                assert!(black_box(engine.observe(&k)).is_some());
                            } else { engine.put(k,input(id,version)); }
                        }
                        "ttl" => {
                            engine.expire(&k,input(id,version),TTL);
                            assert!(engine.renew(&k,Some(TTL*2)));
                            assert!(engine.ttl(&k));
                            assert!(engine.renew(&k,None));
                        }
                        "multi8" => { black_box(engine.multi8(&std::array::from_fn(|offset| key(id+offset)), c.shards)); }
                        "write2" => engine.write2(k,key(id+1),input(id,version),input(id+1,version),c.shards),
                        "counter"|"counter-hot" => { assert!(black_box(engine.increment(k)) > 100); }
                        "sweep" => engine.sweep(c.shards),
                        _ => unreachable!(),
                    }
                    if let Some(t)=t { hist.record((t.elapsed().as_nanos() as u64).max(1)).unwrap(); }
                }
                let elapsed=begin.elapsed().as_nanos();
                finish.wait();
                (hist,elapsed)
            })
        }).collect();
        ready.wait();
        let cpu=cpu_ns();
        start.wait();
        finish.wait();
        let cpu=cpu_ns()-cpu;
        stop.store(true,Ordering::Release);
        let mut wall=0;
        for w in workers { let (h,elapsed)=w.join().unwrap(); hist.add(&h).unwrap(); wall=wall.max(elapsed); aps.push(elapsed); }
        let sample=monitor.join().unwrap();
        max=(max.0.max(sample.0),max.1.max(sample.1));
        (wall,cpu)
    });
    let mut expected=vec![if c.work=="insert" {-1i64} else {0};c.keys];
    if c.work=="sweep" { expected.fill(-1); }
    else {
        for tid in 0..c.callers {
            let mut random=seed(c,tid);
            for i in 0..c.ops {
                let (id,v,r)=step(c,tid,i,&mut random);
                match c.work.as_str() {
                    "write"|"insert"|"ttl" => expected[id]=v as i64,
                    "delete"|"take" => expected[id]=-1,
                    "mixed80" if r%100>=80 => expected[id]=v as i64,
                    "mixed50" if r%100>=50 => expected[id]=v as i64,
                    "write2" => {expected[id]=v as i64;expected[id+1]=v as i64;}
                    "counter"|"counter-hot" => expected[id]+=1,
                    _ => {}
                }
            }
        }
    }
    let verify=|engine: &Engine<T>| {
        for (id,&v) in expected.iter().enumerate() {
            if matches!(c.work.as_str(),"counter"|"counter-hot") {
                engine.check(&key(id),Some(&T::from_number(input(id,0).number()+v)));
            } else { engine.check(&key(id),(v>=0).then(|| input(id,v as usize))); }
        }
    };
    verify(&engine);
    drop(engine);
    let reopen=if c.sync {
        let t=Instant::now();
        let reopened=Engine::<T>::open(c);
        let ns=t.elapsed().as_nanos();
        verify(&reopened);
        Some(ns)
    } else {None};
    let ops=work_count*c.callers;
    let q=|p:f64, minimum| (hist.len()>=minimum).then(||hist.value_at_quantile(p));
    println!("{}",serde_json::json!({"shape":c.shape,"work":c.work,"sync":c.sync,"callers":c.callers,
        "keys":c.keys,"seed":c.seed,"ops":ops,"wall_ns":wall,"thread_wall_ns":aps,"cpu_ns":cpu,"ops_s":ops as f64*1e9/wall as f64,
        "cpu_ns_op":cpu as f64/ops as f64,"rss_kib":max.0,"pss_kib":max.1,"samples":hist.len(),
        "p50_ns":q(0.50,1),"p95_ns":q(0.95,200),"p99_ns":q(0.99,1000),"p999_ns":q(0.999,100_000),
        "sweep_ns":(c.work=="sweep").then_some(wall),"reopen_ns":reopen,"verified_keys":c.keys}));
}

fn main() {
    let c=Case::parse();
    if c.sync { assert!(!Path::new(&c.dir).exists()); }
    let numbers=[[100_000i64,200_000]];
    let texts=[[text(0),text(1)]];
    let records=[[record(0),record(1)]];
    let mixed: [[Mixed;2];7] = [
        [Mixed::Number(100_000),Mixed::Number(200_000)],
        [Mixed::Text(text(0)),Mixed::Text(text(1))],
        [Mixed::Binary(binary(4096,0)),Mixed::Binary(binary(4096,1))],
        [Mixed::List(vec![1,3,5,9]),Mixed::List(vec![2,4,8,16])],
        [Mixed::Map(BTreeMap::from([("count".into(),1)])),Mixed::Map(BTreeMap::from([("count".into(),2)]))],
        [Mixed::Flag(false),Mixed::Flag(true)],
        [Mixed::Record(record(0)),Mixed::Record(record(1))],
    ];
    match c.shape.as_str() {
        "i64" => run(&c,&numbers),
        "text" => run(&c,&texts),
        "bytes64" => run(&c,&[[binary(64,0),binary(64,1)]]),
        "bytes4k" => run(&c,&[[binary(4096,0),binary(4096,1)]]),
        "record" => run(&c,&records),
        "mixed" => run(&c,&mixed),
        "packed" => run(&c,&mixed.map(|versions| versions.map(|v|v.encode()))),
        _ => unreachable!(),
    }
}

