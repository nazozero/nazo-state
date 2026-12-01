use hdrhistogram::Histogram;
use nazo_state::Store;
use serde_json::json;
use std::fs;
use std::sync::{Arc, Barrier, Weak, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const N: usize = 16384;
const WORKERS: usize = 2;
const TTL: usize = 32;
type Value = Arc<[u8; 64]>;
type Engine = Store<usize, Value>;
type Hist = Histogram<u64>;
const NAMES: [&str; 6] = ["all_api", "get_api", "replace_api", "all_due", "get_due", "replace_due"];

fn cpu_ns() -> u64 {
    let mut t=libc::timespec {tv_sec:0,tv_nsec:0};
    assert_eq!(unsafe {libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut t)},0);
    (t.tv_sec as u64)*1_000_000_000 + t.tv_nsec as u64
}
fn pin(cpu:usize){
    let mut set=unsafe {std::mem::zeroed::<libc::cpu_set_t>()};
    unsafe {libc::CPU_SET(cpu,&mut set)};
    assert_eq!(unsafe{libc::sched_setaffinity(0,std::mem::size_of_val(&set),&set)},0);
}
fn ns(d:Duration)->u64 { d.as_nanos().try_into().unwrap() }
fn mix(mut v:u64)->u64 {
    v=(v^(v>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
    v=(v^(v>>27)).wrapping_mul(0x94d049bb133111eb);
    v^(v>>31)
}
fn payload(key:usize, version:u64)->[u8;64]{
    let mut b=[0u8;64];
    for (i,dst) in b.chunks_exact_mut(8).enumerate(){
        dst.copy_from_slice(&mix((key as u64)^version.rotate_left(23)^(i as u64).rotate_left(47)).to_le_bytes());
    }
    b
}
fn phase(name:&str, detail:serde_json::Value){
    let smaps=fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let kb=|field:&str| smaps.lines().find(|l|l.starts_with(field)).unwrap().split_whitespace().nth(1).unwrap().parse::<u64>().unwrap();
    println!("{}",json!({"kind":"phase","name":name,"unix_ns":SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos() as u64,
        "process_cpu_ns":cpu_ns(),"pid":std::process::id(),"rss_KiB":kb("Rss:"),"pss_KiB":kb("Pss:"),"detail":detail}));
}
struct Block {
    h:[Hist;6], late:u64, ttl:u64, ttl_deferred:u64, swept:u64, examined:u64, removed:u64,
}
impl Block {
    fn new()->Self{
        Self{h:std::array::from_fn(|_|Hist::new_with_bounds(1,3_600_000_000_000,3).unwrap()),
             late:0,ttl:0,ttl_deferred:0,swept:0,examined:0,removed:0}
    }
    fn merge(&mut self,b:&Self){
        for (x,y) in self.h.iter_mut().zip(&b.h){x.add(y).unwrap();}
        self.late+=b.late;self.ttl+=b.ttl;self.ttl_deferred+=b.ttl_deferred;
        self.swept+=b.swept;self.examined+=b.examined;self.removed+=b.removed;
    }
    fn emit(&self,window:u64,elapsed:Duration){
        let hist:Vec<_>=NAMES.iter().zip(&self.h).map(|(r,h)|json!({
            "role":r,"count":h.len(),"p95_ns":h.value_at_quantile(0.95),"p99_ns":h.value_at_quantile(0.99),
            "p999_ns":(h.len()>=100000).then(||h.value_at_quantile(0.999))
        })).collect();
        println!("{}",json!({"kind":if window==0{"global"}else{"window"},"window":window,"elapsed_ns":ns(elapsed),
          "cpu_ns":cpu_ns(),"after_cutoff":self.late,"ttl_rounds":self.ttl,"ttl_deferred":self.ttl_deferred,
          "sweeps":self.swept,"sweep_examined":self.examined,"sweep_removed":self.removed,"hist":hist}));
    }
}
fn main(){
    let argv:Vec<_>=std::env::args().collect();
    let minutes:u64=argv[1].parse().unwrap();
    let cpus:Vec<usize>=argv[2].split(',').map(|v|v.parse().unwrap()).collect();
    assert!(minutes==60||minutes==1);assert_eq!(cpus.len(),3);pin(cpus[2]);
    phase("before_store",json!({}));
    let db=Arc::new(Engine::with_shards(N*WORKERS,64));
    for key in 0..N*WORKERS {assert!(db.insert(key,Arc::new(payload(key,0))).is_none());}
    phase("seeded",json!({"resident_keys":db.resident_len()}));
    let barrier=Arc::new(Barrier::new(WORKERS+1));
    let (tx,rx)=mpsc::channel();
    let start=Instant::now()+Duration::from_millis(200);
    let ticks=minutes*60_000;
    let cutoff=start+Duration::from_millis(ticks);
    let cpu0=cpu_ns();
    let mut workers=Vec::new();
    for w in 0..WORKERS{
        let store=db.clone();let send=tx.clone();let ready=barrier.clone();let core=cpus[w];
        workers.push(thread::spawn(move||{
            pin(core);
            let mut versions=vec![0u64;N];
            let mut deadlines=[None;TTL];
            let mut b=Block::new();ready.wait();
            for tick in 0..ticks {
                let due=start+Duration::from_millis(tick);
                thread::sleep(due.saturating_duration_since(Instant::now()));
                for slot in 0..8 {
                    let seq=tick*8+slot;
                    let idx=(mix(seq ^ ((w+1) as u64).rotate_left(37)) as usize)&(N-1);
                    let key=w*N+idx;
                    let expected=payload(key,versions[idx]);
                    let writing=seq%5==0;
                    let t=Instant::now();
                    if writing {
                        versions[idx]+=1;
                        let prev=store.insert(key,Arc::new(payload(key,versions[idx]))).unwrap();
                        assert_eq!(*prev,expected);
                        drop(prev);
                    }else{
                        store.read(&key,|value|assert_eq!(**value.unwrap(),expected));
                    }
                    let end=Instant::now();
                    let api=ns(end-t);let e2e=ns(end-due);let r=if writing {2}else{1};
                    for (i,v) in [(0,api),(r,api),(3,e2e),(3+r,e2e)]{b.h[i].record(v).unwrap();}
                    b.late+=u64::from(end>cutoff);
                }
                if tick%100==0{
                    let i=(tick as usize/100)%TTL;let key=N*WORKERS+w*TTL+i;
                    let now=Instant::now();
                    if deadlines[i].is_some_and(|old|now<old){b.ttl_deferred+=1;}
                    else{
                        assert!(store.read(&key,|v|v.is_none()));
                        let val=payload(key,tick+1);
                        assert!(store.insert_until(key,Arc::new(val),now+Duration::from_secs(60)).is_none());
                        store.read(&key,|v|assert_eq!(**v.unwrap(),val));
                        let expires=Instant::now()+Duration::from_millis(25);
                        assert!(store.set_expiration(&key,Some(expires)));
                        deadlines[i]=Some(expires);b.ttl+=1;
                    }
                }
                if tick%1000==999 && w==0 {
                    let s=store.sweep(64);b.swept+=1;b.examined+=s.examined as u64;b.removed+=s.removed as u64;
                }
                if (tick+1)%60000==0 {
                    send.send(((tick+1)/60000,std::mem::replace(&mut b,Block::new()))).unwrap();
                }
            }
            versions
        }));
    }
    drop(tx);barrier.wait();
    phase("workers_ready",json!({"expected":ticks*8*WORKERS as u64,"cpus":cpus}));
    let mut total=Block::new();
    let mut buckets=std::collections::BTreeMap::new();
    for (minute,block) in rx{
        let (n,data)=buckets.entry(minute).or_insert_with(||(0,Block::new()));
        *n+=1;data.merge(&block);
        if *n==WORKERS{data.emit(minute,start.elapsed());total.merge(data);buckets.remove(&minute);}
    }
    assert!(buckets.is_empty());
    let versions:Vec<_>=workers.into_iter().map(|h|h.join().unwrap()).collect();
    thread::sleep(cutoff.saturating_duration_since(Instant::now()));
    let elapsed=start.elapsed();
    total.emit(0,elapsed);
    assert_eq!(total.h[0].len(),ticks*8*WORKERS as u64);
    assert_eq!(total.h[2].len()*5,total.h[0].len());
    assert_eq!(total.swept,minutes*60);
    assert_eq!(total.ttl+total.ttl_deferred,ticks/100*WORKERS as u64);
    phase("schedule_drained",json!({"elapsed_ns":ns(elapsed),"measured_process_cpu_ns":cpu_ns()-cpu0,
        "cpu_boundary":"pre-worker spawn (including 200 ms lead) through min-window aggregation, join and exposure deadline"}));
    thread::sleep(Duration::from_millis(30));
    db.sweep(64);
    for k in N*WORKERS..N*WORKERS+TTL*WORKERS {assert!(db.read(&k,|v|v.is_none()));}
    assert_eq!(db.resident_len(),N*WORKERS);
    let mut weak=Vec::with_capacity(N*WORKERS);
    for (w,vs) in versions.iter().enumerate(){
        for (i,v) in vs.iter().enumerate(){
            let key=w*N+i;
            weak.push(db.read(&key,|value|{
                let obj=value.unwrap();assert_eq!(**obj,payload(key,*v));
                Arc::downgrade(obj)
            }));
        }
    }
    phase("oracle_complete",json!({"full_values":weak.len(),"ttl_absent":TTL*WORKERS}));
    let removed=N*WORKERS*3/4;
    for k in 0..removed{drop(db.remove(&k).unwrap());}
    db.shrink_to_fit();
    assert_eq!(db.resident_len(),N*WORKERS-removed);
    assert_eq!(weak.iter().filter(|x|Weak::strong_count(x)==0).count(),removed);
    phase("after_remove_and_shrink",json!({"resident":db.resident_len(),"released_strong_owners":removed}));
    assert_eq!(Arc::strong_count(&db),1);
    drop(db);
    assert!(weak.iter().all(|x|x.upgrade().is_none()));
    let verified=weak.len(); drop(weak);drop(versions);drop(total);
    phase("after_normal_drop",json!({"released_strong_owners":verified,"all_weak_handles_released":true}));
    thread::sleep(Duration::from_secs(11));
    phase("post_drop_idle",json!({}));
}
