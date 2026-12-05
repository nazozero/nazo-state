use nazo_state::{ByteStore, MemoryMap, Store};
use std::{hint::black_box, sync::Barrier, time::Instant};

enum Engine { Generic(Store<Vec<u8>, Vec<u8>>), Bytes(ByteStore, bool) }
impl Engine {
    fn insert(&self, key: Vec<u8>, value: Vec<u8>) -> Option<Vec<u8>> {
        match self {
            Self::Generic(db) => MemoryMap::insert(db, key, value),
            Self::Bytes(db, true) => MemoryMap::insert(db, key, value),
            Self::Bytes(db, false) => db.insert(&key, &value),
        }
    }
}
fn key(i: usize) -> Vec<u8> { (i as u128).to_le_bytes().to_vec() }
fn input(i: usize, version: u64, mut v: Vec<u8>) -> Vec<u8> {
    v[..8].copy_from_slice(&(i as u64).to_le_bytes());
    v[8..16].copy_from_slice(&version.to_le_bytes());
    v
}
fn check(v: &[u8], i: usize, version: u64) {
    assert_eq!(v.len(), 16384);
    assert_eq!(&v[..8], &(i as u64).to_le_bytes());
    assert_eq!(&v[8..16], &version.to_le_bytes());
    assert_eq!(black_box(v[16383]), 0x96);
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let db = match a[1].as_str() {
        "generic" => Engine::Generic(Store::new()),
        "borrow" => Engine::Bytes(ByteStore::default(), false),
        "move" => Engine::Bytes(ByteStore::default(), true),
        _ => panic!()
    };
    let seed: u64 = a[2].parse().unwrap();
    let template = vec![0x96; 16384];
    for i in 0..1024 { assert!(db.insert(key(i), input(i, 0, template.clone())).is_none()); }
    let ready = Barrier::new(5);
    let start = Barrier::new(5);
    let done = Barrier::new(5);
    let transfers = std::thread::scope(|s| {
        let mut threads = Vec::new();
        for t in 0..4 {
            let (db, template, ready, start, done) = (&db, &template, &ready, &start, &done);
            threads.push(s.spawn(move || {
                let mut versions = [0_u64; 256];
                let mut rng = seed ^ (31+t as u64);
                ready.wait(); start.wait();
                for _ in 0..16384 {
                    rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
                    let local = rng as usize % 256;
                    let i = 256*t + local;
                    let old = db.insert(key(i), input(i, versions[local]+1, template.clone())).unwrap();
                    check(&old, i, versions[local]); versions[local]+=1;
                }
                done.wait(); versions
            }));
        }
        ready.wait(); let clock = Instant::now(); start.wait(); done.wait();
        let elapsed=clock.elapsed().as_nanos();
        for (t,thread) in threads.into_iter().enumerate() {
            for (local, version) in thread.join().unwrap().into_iter().enumerate() {
                let i=t*256+local;
                let old=db.insert(key(i),vec![]).unwrap();
                check(&old,i,version);
                assert!(old[16..].iter().all(|&b| b==0x96));
            }
        }
        elapsed
    });
    println!("65536 {transfers}");
}
