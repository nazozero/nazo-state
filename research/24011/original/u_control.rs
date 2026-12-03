// Independent review driver. Built identically on two source trees, apart from opener selection.
#![allow(unexpected_cfgs)]
use nazo_state::{FixedClock, PersistentStore, WriteStore};
use std::{env, fs, path::Path, time::Instant};

const BIG: usize = 32 * 1024 * 1024;
unsafe extern "C" {
    fn clock_gettime(clock: i32, ts: &mut [i64; 2]) -> i32;
}
fn cpu_ns() -> i64 {
    let mut ts = [0; 2];
    assert_eq!(unsafe {clock_gettime(2, &mut ts)}, 0);
    ts[0] * 1_000_000_000 + ts[1]
}
fn kb(text: &str, key: &str) -> usize {
    text.lines().find_map(|l| l.strip_prefix(key)).unwrap().split_whitespace().next().unwrap().parse().unwrap()
}
fn open<const SYNC: bool>(path: &Path) -> PersistentStore<Vec<u8>,Vec<u8>,SYNC> {
    #[cfg(split_candidate)]
    return PersistentStore::open_bytes_with_shards_and_clock(path,64,FixedClock::new()).unwrap();
    #[cfg(not(split_candidate))]
    return PersistentStore::open_with_shards_and_clock(path,64,FixedClock::new()).unwrap();
}
fn val(i: usize)->u8 { (i.wrapping_mul(31)^(i>>17)) as u8 }
fn cross(path: &Path) {
    let t = Instant::now();
    let db = open::<false>(path);
    let ns = t.elapsed().as_nanos();
    let peak = kb(&fs::read_to_string("/proc/self/status").unwrap(),"VmHWM:");
    assert_eq!(db.resident_len().unwrap(),1);
    db.read(&[9u8][..],|v| {
        let b = v.unwrap();
        assert_eq!(b.len(),BIG);
        assert!(b.iter().enumerate().all(|(i,&x)| x==val(i)));
    }).unwrap();
    drop(db);
    println!("{ns} {peak} {} 1", t.elapsed().as_nanos());
}
fn hot<const SYNC: bool>(path: &Path) {
    const KEYS: usize=256;
    const N: usize=20000;
    let db = open::<SYNC>(path);
    let keys: Vec<_> = (0..KEYS as u64).map(|n| n.to_le_bytes().to_vec()).collect();
    let values: Vec<_> = (0..256usize).map(|n| [n as u8;64].to_vec()).collect();
    let mut expected=vec![0usize;KEYS];
    for k in &keys {db.insert(k.clone(),values[0].clone()).unwrap();}
    db.durability_barrier().unwrap();
    let mut reads = Vec::with_capacity(4*N/5);
    let mut writes = Vec::with_capacity(N/5);
    let mut rng=0x49350dau64;
    let cpu=cpu_ns();
    let begin=Instant::now();
    for i in 0..N {
        rng^=rng<<13; rng^=rng>>7; rng^=rng<<17;
        let k=rng as usize % KEYS;
        if i%5==0 {
            let v=(expected[k]+1)%256;
            let t=Instant::now();
            db.insert(keys[k].clone(),values[v].clone()).unwrap();
            writes.push(t.elapsed().as_nanos());
            expected[k]=v;
        } else {
            let t=Instant::now();
            let correct=db.read(keys[k].as_slice(),|x|x==Some(&values[expected[k]])).unwrap();
            reads.push(t.elapsed().as_nanos());
            assert!(correct);
        }
    }
    let elapsed=begin.elapsed().as_nanos();
    let cpu=cpu_ns()-cpu;
    let mem=fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let rss=kb(&mem,"Rss:"); let pss=kb(&mem,"Pss:");
    let p = |v: &Vec<u128>, pct:usize| v[(v.len()*pct).div_ceil(100)-1];
    reads.sort_unstable(); writes.sort_unstable();
    db.durability_barrier().unwrap();
    drop(db);
    let check=open::<SYNC>(path);
    assert_eq!(check.resident_len().unwrap(),KEYS);
    for (i,k) in keys.iter().enumerate() {
        assert!(check.read(k.as_slice(),|x| x==Some(&values[expected[i]])).unwrap());
    }
    println!("{elapsed} {cpu} {rss} {pss} {} {} {} {} {} {} {KEYS}",reads.len(),writes.len(),p(&reads,95),p(&reads,99),p(&writes,95),p(&writes,99));
}
fn main() {
    let args: Vec<_>=env::args().collect();
    let path=Path::new(&args[2]);
    match args[1].as_str() {
        "seed-cross" => {
            let db=WriteStore::open_with_shards(path,64).unwrap();
            db.insert(vec![9u8], (0..BIG).map(val).collect::<Vec<_>>()).unwrap();
            db.checkpoint().unwrap();
        }
        "cross" => cross(path),
        "write" => hot::<false>(path),
        "sync" => hot::<true>(path),
        _ => panic!("unknown cell"),
    }
}
