use kevy_embedded::{Config, Store as Kevy};
use nazo_state::Store;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, hint::black_box, sync::Barrier, thread, time::Instant};

type Key = [u8; 16];

fn key(i: usize) -> Key {
    let mut k = [0; 16];
    k[..8].copy_from_slice(&(i as u64).wrapping_mul(0x9e3779b97f4a7c15).rotate_left(17).to_le_bytes());
    k[8..].copy_from_slice(&(i as u64).to_be_bytes());
    k
}

fn next(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

trait Value: Sync + Send + Sized {
    fn seeded(i: usize, seed: u64) -> Self;
    fn marker(&self) -> u64;
    fn from_wire(raw: &[u8]) -> u64;
    fn store(&self, db: &Kevy, k: &Key);
}

fn byte_marker(bytes: &[u8]) -> u64 {
    bytes.len() as u64 ^ (u64::from(bytes[0]) << 20) ^ (u64::from(bytes[bytes.len() - 1]) << 28)
}

impl Value for Vec<u8> {
    fn seeded(i: usize, seed: u64) -> Self {
        let mut x = (i as u64 ^ seed) | 1;
        (0..4096).map(|_| next(&mut x) as u8).collect()
    }
    fn marker(&self) -> u64 { byte_marker(self) }
    fn from_wire(raw: &[u8]) -> u64 { byte_marker(raw) }
    fn store(&self, db: &Kevy, k: &Key) { db.set(k, self).unwrap(); }
}

#[derive(Serialize, Deserialize)]
struct Record {
    revision: u64, user: String, consent: bool, labels: Vec<String>, counts: BTreeMap<String,i64>,
}

impl Value for Record {
    fn seeded(i: usize, seed: u64) -> Self {
        let v = i as u64 ^ seed;
        Self { revision: v, user: format!("访客-{v}"), consent: v & 1 == 0,
            labels: vec!["汉字".into(),"profile".into()],
            counts: BTreeMap::from([("views".into(), (v % 127) as i64), ("edits".into(), 18)]) }
    }
    fn marker(&self) -> u64 {
        self.revision ^ byte_marker(self.user.as_bytes()) ^ self.counts["views"] as u64 ^ self.labels.len() as u64
    }
    fn from_wire(raw: &[u8]) -> u64 { postcard::from_bytes::<Self>(raw).unwrap().marker() }
    fn store(&self, db: &Kevy, k: &Key) { db.set(k, &postcard::to_stdvec(self).unwrap()).unwrap(); }
}

trait Backend<V: Value>: Sync {
    fn put(&self, k: Key, value: V);
    fn read(&self, k: &Key) -> u64;
    fn take(&self, k: &Key) -> u64;
    fn present(&self, k: &Key) -> bool;
}
impl<V: Value> Backend<V> for Store<Key,V> {
    fn put(&self, k: Key, value: V) { assert!(self.insert(k,value).is_none()); }
    fn read(&self, k: &Key) -> u64 { self.read(k, |v| v.unwrap().marker()) }
    fn take(&self, k: &Key) -> u64 { self.remove(k).unwrap().marker() }
    fn present(&self, k: &Key) -> bool { self.read(k, |v| v.is_some()) }
}
impl<V: Value> Backend<V> for Kevy {
    fn put(&self, k: Key, v: V) { v.store(self,&k); }
    fn read(&self, k: &Key) -> u64 { self.get_with(k, |v| V::from_wire(v.unwrap())).unwrap() }
    fn take(&self, k: &Key) -> u64 { V::from_wire(&self.getdel(k).unwrap().unwrap()) }
    fn present(&self, k: &Key) -> bool { self.get_with(k, |v| v.is_some()).unwrap() }
}

fn cpu() -> u64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    assert_eq!(unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut t) },0);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}
fn pin(c: usize) {
    unsafe {
        let mut mask: libc::cpu_set_t=std::mem::zeroed();
        libc::CPU_SET(c,&mut mask);
        assert_eq!(libc::sched_setaffinity(0,std::mem::size_of_val(&mask),&mask),0);
    }
}
fn run<V: Value, B: Backend<V>, const TAKE: bool>(db: B, seed: u64, cpus: &[usize]) {
    let n = if TAKE {65536} else {4096};
    let callers = cpus.len();
    let span = n / callers;
    let iterations = if TAKE {span} else {524288};
    // Measure ownership of the original business object, including its construction.
    let full_start = Instant::now();
    let mut markers = Vec::with_capacity(n);
    for i in 0..n {
        let v = V::seeded(i,seed);
        markers.push(v.marker());
        db.put(key(i),v);
    }
    let load_ns = full_start.elapsed().as_nanos();
    let ready = Barrier::new(callers+1);
    let start = Barrier::new(callers+1);
    let end = Barrier::new(callers+1);
    let (wall_ns, cpu_ns, actual) = thread::scope(|scope| {
        let workers: Vec<_> = cpus.iter().enumerate().map(|(t,&c)| {
            let (ready,start,end,db) = (&ready,&start,&end,&db);
            scope.spawn(move || {
                pin(c);
                let mut rng = seed + (t as u64+1)*17387;
                let mut checksum = 0u64;
                ready.wait();
                start.wait();
                for i in 0..iterations {
                    let id = t*span + if TAKE {i} else {next(&mut rng) as usize % span};
                    let k = key(id);
                    let mark = if TAKE {db.take(&k)} else {db.read(&k)};
                    checksum = checksum.wrapping_add(black_box(mark));
                }
                end.wait();
                checksum
            })
        }).collect();
        ready.wait();
        let clock = cpu();
        let begin = Instant::now();
        start.wait();
        end.wait();
        let ns = begin.elapsed().as_nanos();
        let used = cpu()-clock;
        (ns,used,workers.into_iter().map(|t|t.join().unwrap()).collect::<Vec<_>>())
    });
    let before_check = Instant::now();
    for (t, &got) in actual.iter().enumerate() {
        let mut rng = seed + (t as u64+1)*17387;
        let expected = (0..iterations).fold(0u64, |acc,i| {
            let slot = if TAKE {i} else {next(&mut rng) as usize % span};
            acc.wrapping_add(markers[t*span+slot])
        });
        assert_eq!(got, expected);
    }
    for i in 0..n { assert_eq!(db.present(&key(i)), !TAKE); }
    let verify_ns=before_check.elapsed().as_nanos();
    let begin_drop = Instant::now();
    drop(db);
    let drop_ns=begin_drop.elapsed().as_nanos();
    let life_ns=full_start.elapsed().as_nanos();
    let ops = iterations*callers;
    println!("{}",serde_json::json!({"ops":ops,"verified_keys":n,"ops_s":ops as f64*1e9/wall_ns as f64,
        "cpu_ns_op":cpu_ns as f64/ops as f64,"wall_ns":wall_ns,"load_ns":load_ns,"drop_ns":drop_ns,
        "verify_ns":verify_ns,"lifecycle_ns":life_ns,"store_size":std::mem::size_of::<Store<Key,V>>()}));
}

fn dispatch<V: Value,const TAKE:bool>(engine:&str,shards:usize,seed:u64,cpus:&[usize]) {
    match engine {
        "nazo" => run::<V,_,TAKE>(Store::with_shards(0,shards), seed,cpus),
        "kevy" => run::<V,_,TAKE>(Kevy::open(Config::default().with_shards(shards).with_ttl_reaper_manual()).unwrap(),seed,cpus),
        _ => panic!("unknown engine"),
    }
}
fn main() {
    let args:Vec<_>=std::env::args().collect();
    let cpus:Vec<_>=args[5].split(',').map(|v|v.parse().unwrap()).collect();
    let shards=args[3].parse().unwrap();
    let seed=args[4].parse().unwrap();
    match args[2].as_str() {
        "read" => dispatch::<Vec<u8>,false>(&args[1],shards,seed,&cpus),
        "take" => dispatch::<Record,true>(&args[1],shards,seed,&cpus),
        _ => panic!("unknown operation"),
    }
}
