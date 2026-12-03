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
fn payload(templates:&[Vec<u8>], k:usize, rev:u64)->Vec<u8>{
    let mut v=templates[k%templates.len()].clone();
    v[..8].copy_from_slice(&(k as u64).to_le_bytes());v[8..16].copy_from_slice(&rev.to_le_bytes());v
}
fn main(){
    let dir=PathBuf::from(env::args().nth(1).unwrap());let seed:u64=env::var("SEED").unwrap().parse().unwrap();
    let timed=env::var("TIMED").unwrap()=="yes";let n:usize=env::var("KEYS").unwrap().parse().unwrap();let size:usize=env::var("BYTES").unwrap().parse().unwrap();let periods=8;let steps=2048;
    let tpl:Vec<_>=(0..256).map(|i|{let mut v=value(i,seed);v.truncate(size);v}).collect();let cpu_start=process_cpu();let life=Instant::now();
    let db=Backend::open(&dir);for k in 0..n {db.insert(k as u64,payload(&tpl,k,0));}db.save();
    let start=Barrier::new(5);let end=Barrier::new(5);let cpu=process_cpu();let timer=Instant::now();let mut saves=Vec::new();
    let results=thread::scope(|scope|{
        let mut jobs=Vec::new();for tid in 0..4 {
            let (db,tpl,start,end)=(&db,&tpl,&start,&end);
            jobs.push(scope.spawn(move|| {
                let mut expected=vec![0;n/4];let mut samples=Vec::with_capacity(if timed {periods*steps}else{0});
                for epoch in 0..periods {start.wait();
                    for j in 0..steps {let t=timed.then(Instant::now);
                        let ix=mix(((epoch*steps+j) as u64)^seed.wrapping_add(tid as u64*1237)) as usize%(n/4);
                        let k=ix*4+tid;let rev=(epoch*steps+j+1) as u64;
                        db.insert(k as u64,payload(tpl,k,rev));if let Some(t)=t { samples.push(t.elapsed().as_nanos()); }expected[ix]=rev;
                    }
                    end.wait();
                }(expected,samples)
            }));
        }
        for _ in 0..periods {start.wait();let t=Instant::now();db.save();saves.push(t.elapsed().as_nanos());end.wait();}
        jobs.into_iter().map(|j|j.join().unwrap()).collect::<Vec<_>>()
    });
    let wall=timer.elapsed().as_nanos();let hot_cpu=process_cpu()-cpu;
    let verify=|db:&Backend|for k in 0..n {let v=payload(&tpl,k,results[k%4].0[k/4]);db.read(&(k as u64),|got|assert_eq!(got,Some(v.as_slice())))};
    verify(&db);db.save();let pss=mem("Pss:");drop(db);let t=Instant::now();let reopened=Backend::open(&dir);
    let open=t.elapsed().as_nanos();verify(&reopened);drop(reopened);
    let life_ns=life.elapsed().as_nanos();let life_cpu=process_cpu()-cpu_start;
    let mut samples:Vec<_>=results.into_iter().flat_map(|(_,s)|s).collect();samples.sort_unstable();saves.sort_unstable();
    let q=|parts:usize|timed.then(||samples[(samples.len()*parts).div_ceil(1000)-1]);let ops=4*periods*steps;
    println!("{}",json!({"ops":ops,"bytes":size,"keys":n,"checked":2*n,"wall":wall,"hot_cpu":hot_cpu,"life":life_ns,"life_cpu":life_cpu,"reopen":open,"saves":saves,"pss":pss,"peak":mem("VmHWM:"),"p95":q(950),"p99":q(990),"p999":q(999),"count":samples.len()}));
}
