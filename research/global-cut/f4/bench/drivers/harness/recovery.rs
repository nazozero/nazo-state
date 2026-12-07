use kevy_embedded::{Config, Store as Kevy};
use nazo_state::{FixedClock, WriteStore};
use std::{env, fs, path::Path, time::Instant};
type Db = WriteStore<Vec<u8>, Vec<u8>>;
const N: usize = 8192;
const SIZE: usize = 4096;
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn key(i: usize) -> [u8; 8] { mix((i as u64)^0xf02191bd).to_le_bytes() }
fn fill(i: usize, out: &mut [u8]) {
    let mut x = mix(i as u64 ^ 0xc1015012);
    for b in out.chunks_exact_mut(8) {
        x=x.wrapping_add(0x9e3779b97f4a7c15);
        b.copy_from_slice(&mix(x).to_le_bytes());
    }
}
fn kevy(p: &Path) -> Kevy {
    Kevy::open(Config::default().with_shards(64).with_ttl_reaper_manual().with_persist(p).without_aof()).unwrap()
}
fn kb(file: &str, field: &str) -> u64 {
    fs::read_to_string(file).unwrap().lines().find_map(|l|l.strip_prefix(field)).unwrap().split_whitespace().next().unwrap().parse().unwrap()
}
fn cpu() -> u64 {
    let mut ts=libc::timespec{tv_sec:0,tv_nsec:0};
    assert_eq!(unsafe {libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut ts)},0);
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}
fn measure<T>(open:impl FnOnce()->T, check:impl Fn(&T,&[u8],&[u8])) {
    let c=cpu();let t=Instant::now();let db=open();
    let ns=t.elapsed().as_nanos();let open_cpu=cpu()-c;
    let hwm=kb("/proc/self/status","VmHWM:");
    let rss=kb("/proc/self/smaps_rollup","Rss:");let pss=kb("/proc/self/smaps_rollup","Pss:");
    let mut v=vec![0;SIZE];
    for i in 0..N {fill(i,&mut v);check(&db,&key(i),&v);}
    drop(db);
    let total=t.elapsed().as_nanos();let total_cpu=cpu()-c;
    println!("{}",serde_json::json!({"open_ns":ns,"open_cpu":open_cpu,"open_hwm":hwm,"rss":rss,"pss":pss,"total_ns":total,"total_cpu":total_cpu,"checked":N,"bytes":N*SIZE}));
}
fn main() {
    let a:Vec<_>=env::args().collect();let dir=Path::new(&a[2]);
    match a[1].as_str() {
        "seed"=>{
            let n=Db::open_with_shards(dir.join("nazo"),64).unwrap();let k=kevy(&dir.join("kevy"));
            let mut v=vec![0;SIZE];
            for i in 0..N {fill(i,&mut v);let key=key(i);n.insert(key.to_vec(),v.clone()).unwrap();k.set(&key,&v).unwrap();}
            n.written_prefix().unwrap().sync().unwrap();n.checkpoint().unwrap();assert!(k.save_snapshot().unwrap());
        },
        "generic"|"explicit"=>{
            let path=dir.join("nazo");let clock=FixedClock::new();
            measure(||if a[1]=="generic"{Db::open_with_shards_and_clock(&path,64,clock)}else{Db::open_bytes_with_shards_and_clock(&path,64,clock)}.unwrap(),|s,k,v|s.read(k,|got|assert_eq!(got.unwrap().as_slice(),v)).unwrap())
        },
        "kevy"=>measure(||kevy(&dir.join("kevy")),|s,k,v|s.get_with(k,|got|assert_eq!(got.unwrap(),v)).unwrap()),
        _=>panic!("unknown arm")
    }
}
