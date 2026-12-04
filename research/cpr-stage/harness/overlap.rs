use kevy_embedded::{Config, Store as Kevy};
enum Backend { Delta(nazo_state::DeltaStore<Vec<u8>,Vec<u8>>), Kevy(Kevy) }
fn binary_key(k:u64)->Vec<u8> { mix(k).to_le_bytes().into() }
fn shards()->usize {std::env::var("SHARDS").unwrap().parse().unwrap()}
impl Backend {
    fn open(path:&std::path::Path)->Self {
        if std::env::var("ARM").unwrap()=="kevy" {
            Self::Kevy(Kevy::open(Config::default().with_persist(path).without_aof().with_shards(shards()).with_ttl_reaper_manual()).unwrap())
        } else {
            Self::Delta(nazo_state::DeltaStore::open_binary_with_clock_and_dirty_limit(path,shards(),nazo_state::FixedClock::new(),128).unwrap())
        }
    }
    fn insert(&self,k:u64,v:Vec<u8>) {
        let key=binary_key(k);
        match self { Self::Delta(s)=>{s.insert(key,v);}, Self::Kevy(s)=>{s.set(&key,&v).unwrap();} }
    }
    fn read<R>(&self,k:&u64,f:impl FnOnce(Option<&[u8]>)->R)->R {
        let key=binary_key(*k);
        match self { Self::Delta(s)=>s.read(&key,|v|f(v.map(Vec::as_slice))), Self::Kevy(s)=>s.get_with(&key,f).unwrap() }
    }
    fn save(&self) { match self { Self::Delta(s)=>match std::env::var("ARM").unwrap().as_str() {
  "prior"=>s.compact_bytes_cutrelease().unwrap(),
  _=>panic!("invalid arm")
},Self::Kevy(s)=>assert!(s.save_snapshot().unwrap())} }
}
fn process_cpu()->u64 { let mut t=std::mem::MaybeUninit::uninit();assert_eq!(unsafe{libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,t.as_mut_ptr())},0);let t=unsafe{t.assume_init()};(t.tv_sec as u64)*1000000000+t.tv_nsec as u64 }
fn mem(field:&str)->u64 { let path=if field=="Pss:"{"/proc/self/smaps_rollup"}else{"/proc/self/status"};std::fs::read_to_string(path).unwrap().lines().find(|l|l.starts_with(field)).unwrap().split_whitespace().nth(1).unwrap().parse().unwrap() }

use serde_json::json;
use std::{
    env,
    path::PathBuf,
    sync::{Arc, Barrier},
    thread,
    time::{Duration, Instant},
};

const OPS: usize = 3000;
const PERIOD: Duration = Duration::from_micros(1000);
fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn key(i: usize, n: usize, stream: u64) -> u64 {
    mix(i as u64 + stream) % n as u64
}
fn value(k: u64, generation: u64) -> Vec<u8> {
    let mut v = vec![0; 4096];
    v[..8].copy_from_slice(&k.to_le_bytes());
    v[8..16].copy_from_slice(&generation.to_le_bytes());
    for (i, chunk) in v[16..].chunks_exact_mut(8).enumerate() {
        chunk.copy_from_slice(&mix(k ^ generation.rotate_left(17) ^ i as u64).to_le_bytes());
    }
    v
}
fn sleep_until(t: Instant) {
    if let Some(d) = t.checked_duration_since(Instant::now()) {
        thread::sleep(d);
    }
}
#[derive(Clone, Copy)]
struct Sample {
    due: Instant,
    start: Instant,
    end: Instant,
}
fn percentile(mut v: Vec<u128>, pct: usize) -> u128 {
    v.sort_unstable();
    v[(v.len() * pct).div_ceil(100) - 1]
}
fn p999(samples:&[u128])->Option<u128> {
    if samples.len()<10000{return None;}
    let mut v=samples.to_vec();v.sort_unstable();Some(v[(v.len()*999).div_ceil(1000)-1])
}
fn stats(samples: &[Sample], saves: &[(Instant, Instant)]) -> serde_json::Value {
    let queue_api: Vec<_> = samples.iter().map(|s| (s.end - s.due).as_nanos()).collect();
    let api: Vec<_> = samples
        .iter()
        .map(|s| (s.end - s.start).as_nanos())
        .collect();
    json!({"count":samples.len(),"api_p999_ns":p999(&api),"queue_api_p999_ns":p999(&queue_api), "queue_api_p99_ns":percentile(queue_api.clone(),99), "queue_api_max_ns":queue_api.iter().max().unwrap(), "api_p95_ns":percentile(api.clone(),95),"api_p99_ns":percentile(api.clone(),99), "api_max_ns":api.iter().max().unwrap(), "during_save_completions":saves.iter().map(|(a,b)| samples.iter().filter(|s| s.end >= *a && s.end <= *b).count()).collect::<Vec<_>>()})
}
fn main() {
    let args: Vec<_> = env::args().collect();
    assert_eq!(args.len(), 3, "pause <256|4096> <new-db-directory>");
    let n: usize = args[1].parse().unwrap();
    assert!(n == 256 || n == 4096);
    let begin_all=Instant::now(); let cpu0=process_cpu(); let seed:u64=env::var("SEED").unwrap().parse().unwrap(); let path = PathBuf::from(&args[2]);
    let store = Arc::new(Backend::open(&path));
    for k in 0..n as u64 {
        store.insert(k, value(k, 0));
    }
    let writers:usize=env::var("WRITERS").unwrap().parse().unwrap(); assert!(n%writers==0);let barrier = Arc::new(Barrier::new(writers+2));
    let start = Instant::now() + Duration::from_millis(20);
    let reader = {
        let s = store.clone();
        let b = barrier.clone();
        thread::spawn(move || {
            b.wait();
            let mut samples = Vec::with_capacity(OPS);
            for i in 0..OPS {
                let due = start + PERIOD * i as u32;
                sleep_until(due);
                let begin = Instant::now();
                let k = key(i, n, 0x1234+seed);
                s.read(&k, |v| {
                    let v = v.unwrap();
                    assert_eq!(v.len(), 4096);
                    assert_eq!(&v[..8], &k.to_le_bytes());
                    std::hint::black_box(v[4095]);
                });
                samples.push(Sample {
                    due,
                    start: begin,
                    end: Instant::now(),
                });
            }
            samples
        })
    };
    let workers:Vec<_>=(0..writers).map(|tid|{
        let s = store.clone();
        let b = barrier.clone();
        thread::spawn(move || {
            b.wait();
            let mut samples = Vec::with_capacity(OPS);
            for i in 0..OPS {
                let due = start + PERIOD * i as u32;
                sleep_until(due);
                let begin = Instant::now();
                let k=key(i,n/writers,0x9876+seed+tid as u64*131)*writers as u64+tid as u64;
                s.insert(k, value(k, i as u64 + 1));
                samples.push(Sample {
                    due,
                    start: begin,
                    end: Instant::now(),
                });
            }
            samples
        })
    }).collect();
    barrier.wait();
    let mut saves = Vec::new();
    for ms in [700, 1500, 2300] {
        sleep_until(start + Duration::from_millis(ms));
        let a = Instant::now();
        store.save();
        saves.push((a, Instant::now()));
    }
    let reads = reader.join().unwrap();
    let writes:Vec<_>=workers.into_iter().flat_map(|w|w.join().unwrap()).collect();
    let pss=mem("Pss:"); let wall=start.elapsed().as_nanos(); let mut expected = vec![0u64; n];
    for i in 0..OPS {
        for tid in 0..writers {expected[key(i,n/writers,0x9876+seed+tid as u64*131) as usize*writers+tid]=i as u64+1;}
    }
    for (k, &g) in expected.iter().enumerate() {
        store

            .read(&(k as u64), |v| assert_eq!(v.unwrap(), value(k as u64,g).as_slice()));
    }
    store.save();
    drop(store);
    let reopen_start=Instant::now();let reopened = Backend::open(&path);let reopen_ns=reopen_start.elapsed().as_nanos();
    for (k, &g) in expected.iter().enumerate() {
        reopened

            .read(&(k as u64), |v| assert_eq!(v.unwrap(), value(k as u64,g).as_slice()));
    }
    drop(reopened);
    println!(
        "{}",
        json!({"keys":n,"value_bytes":4096,"shards":shards(),"writers":writers,"period_us":1000,"peak_kib":mem("VmHWM:"),"pss_kib":pss,"cpu_ns":process_cpu()-cpu0,"wall_ns":wall,"life_ns":begin_all.elapsed().as_nanos(),"reopen_ns":reopen_ns,"reads":stats(&reads,&saves),"writes":stats(&writes,&saves),"saves_ms":saves.iter().map(|(a,b)| (*b-*a).as_secs_f64()*1000.0).collect::<Vec<_>>(),"save_start_ms":saves.iter().map(|(a,_)| a.saturating_duration_since(start).as_secs_f64()*1000.0).collect::<Vec<_>>(),"verified_live":n,"verified_reopen":n})
    );
}
