use hdrhistogram::Histogram;
use kevy_embedded::{Config, Store as Kevy};
use nazo_state::Store;
use serde_json::{json, Value};
use std::{io::{self, Write}, time::{Duration, Instant}};

type Key = [u8; 8];
const SHARDS: usize = 64;
const BASE: usize = 4096;
const COHORT: usize = 1024;
const BYTES: usize = 256;

fn key(epoch: usize, i: usize) -> Key {
    (((epoch as u64) << 32) | i as u64).to_be_bytes()
}
fn val(i: usize, epoch: u64) -> [u8; BYTES] {
    let mut v = [0u8; BYTES];
    v[..8].copy_from_slice(&(i as u64).to_le_bytes());
    v[8..16].copy_from_slice(&epoch.to_le_bytes());
    v[BYTES-1] = (epoch ^ i as u64) as u8;
    v
}
enum Engine { N(Store<Key,Vec<u8>>), K(Kevy) }
impl Engine {
    fn new(which: &str) -> Self {
        match which {
            "nazo" => Self::N(Store::with_shards(0,SHARDS)),
            "kevy" => Self::K(Kevy::open(Config::default().with_shards(SHARDS).with_ttl_reaper_manual()).unwrap()),
            _=>panic!("expected nazo or kevy"),
        }
    }
    fn put(&self,k:Key,v:&[u8],ttl:Option<Instant>) {
        match(self,ttl) {
            (Self::N(s),None)=>{s.insert(k,v.to_vec());}
            (Self::K(s),None)=>{assert!(s.set(&k,v).unwrap());}
            (Self::N(s),Some(t))=>{s.insert_until(k,v.to_vec(),t);}
            (Self::K(s),Some(t))=>{assert!(s.set_with_ttl(&k,v,t.checked_duration_since(Instant::now()).unwrap()).unwrap());}
        }
    }
    fn renew(&self,k:Key,t:Instant) {
        let ok=match self {
            Self::N(s)=>s.set_expiration(&k,Some(t)),
            Self::K(s)=>s.expire(&k,t.checked_duration_since(Instant::now()).unwrap()).unwrap(),
        };
        assert!(ok,"renewal failed");
    }
    fn check(&self,k:&Key,expected:Option<&[u8]>) {
        let ok=match self {
            Self::N(s)=>s.read(k,|v|v.map(Vec::as_slice)==expected),
            Self::K(s)=>s.get_with(k,|v|v==expected).unwrap(),
        };
        assert!(ok,"value mismatch for {k:?}");
    }
    fn resident(&self)->usize {
        match self { Self::N(s)=>s.resident_len(),Self::K(s)=>s.dbsize() }
    }
    fn reclaim(&self)->(usize,u64,u64) {
        let (mut calls,mut examined,mut removed)=(0,0,0);
        while self.resident()>BASE {
            match self {
                Self::N(s)=>{let r=s.sweep(SHARDS); examined+=r.examined as u64;removed+=r.removed as u64;}
                Self::K(s)=>{let r=s.tick();examined+=r.sampled as u64;removed+=r.expired as u64;
                    s.for_each_shard(|x|drop(x.take_expired_keys()));}
            }
            calls+=1;
            assert!(calls<2000,"reclaim did not converge");
        }
        (calls,examined,removed)
    }
}
fn histogram()->Histogram<u64> { Histogram::new_with_bounds(1,120_000_000_000,3).unwrap() }
fn record(h:&mut Histogram<u64>,n:u64) { h.record(n.max(1)).unwrap(); }
fn quant(h:&Histogram<u64>)->Value {
    json!({"n":h.len(),"p95":h.value_at_quantile(0.95),"p99":h.value_at_quantile(0.99),
        "p999":h.value_at_quantile(0.999),"max":h.max()})
}
fn ns(d: Duration)->u64 { d.as_nanos().try_into().unwrap() }
fn cpu()->u64 {
    let mut t=libc::timespec{tv_sec:0,tv_nsec:0};
    assert_eq!(unsafe{libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut t)},0);
    t.tv_sec as u64*1_000_000_000+t.tv_nsec as u64
}
fn memory()->(usize,usize) {
    let s=std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let get=|k:&str|s.lines().find_map(|l|l.strip_prefix(k))
        .unwrap().split_whitespace().next().unwrap().parse::<usize>().unwrap();
    (get("Rss:"),get("Pss:"))
}
fn main(){
    let a:Vec<_>=std::env::args().collect();
    assert!(a.len()==4,"engine cycles offered_per_second");
    let seconds:usize=a[2].parse().unwrap();
    let rate:usize=a[3].parse().unwrap();
    assert!((15_000..=1_000_000).contains(&rate)&&seconds>0);
    let s=Engine::new(&a[1]);
    let mut versions=vec![0;BASE];
    for i in 0..BASE { s.put(key(0,i),&val(i,0),None); }
    let mut h_api=histogram(); let mut h_queue=histogram(); let mut h_e2e=histogram();
    let start=Instant::now(); let cpu_start=cpu();
    let mut prev=cpu_start;
    let mut prev_window=start;
    for c in 0..seconds {
        h_api.reset(); h_queue.reset(); h_e2e.reset();
        let t=start+Duration::from_secs(c as u64);
        let short=t+Duration::from_millis(450);
        let extended=t+Duration::from_millis(750);
        let mut maintenance=json!(null);
        let mut certify_ns=0u64;
        let mut probe_ns=0u64;
        let mut writes=0;
        for j in 0..rate {
            let scheduled=t+Duration::from_nanos(j as u64*1_000_000_000/rate as u64);
            if let Some(wait)=scheduled.checked_duration_since(Instant::now()) {std::thread::sleep(wait);}
            if j==rate*60/100 {
                let pre=Instant::now();
                assert!(pre>short+Duration::from_millis(4)&&pre<extended-Duration::from_millis(4),"missed renewal witness window");
                s.check(&key(c+1,1),None);
                s.check(&key(c+1,0),Some(&val(0,(c+1) as u64)));
                assert!(Instant::now()<extended);
                probe_ns=ns(pre.elapsed());
            }
            if j==rate*82/100 {
                let pre=Instant::now();
                let before=s.resident();
                let (calls,examined,removed)=s.reclaim();
                let after=s.resident();
                let done=Instant::now();
                assert_eq!(after,BASE);
                maintenance=json!({"start_from_run_ns":ns(pre-start),"end_from_run_ns":ns(done-start),
                    "duration_ns":ns(done-pre),"before":before,"after":after,"calls":calls,
                    "examined_or_sampled":examined,"removed":removed});
                let check=Instant::now();
                for i in 0..COHORT {s.check(&key(c+1,i),None);}
                for (i,version) in versions.iter().enumerate() {s.check(&key(0,i),Some(&val(i,*version)));}
                certify_ns=ns(check.elapsed());
            }
            // Key scheduling/payload construction precedes API entry and stays in delivered latency.
            let h=(j as u64).wrapping_add((c as u64)*0x9839).wrapping_mul(0x9e3779b97f4a7c15).rotate_left(27);
            let i=if h%5<4 {(h as usize >> 19)%64} else {(h as usize >> 19)%BASE};
            let is_write=h%7==0;
            let version=if is_write {(c*rate+j+1) as u64} else {versions[i]};
            let (k,v)=if j<COHORT {(key(c+1,j),val(j,(c+1) as u64))}
                else if j<COHORT+COHORT/2 {(key(c+1,(j-COHORT)*2),[0;BYTES])}
                else {(key(0,i),val(i,version))};
            let entry=Instant::now();
            if j<COHORT {assert!(entry<short-Duration::from_millis(4));s.put(k,&v,Some(short));}
            else if j<COHORT+COHORT/2 {assert!(entry<short-Duration::from_millis(4));s.renew(k,extended);}
            else if is_write {s.put(k,&v,None);versions[i]=version;writes+=1;}
            else {s.check(&k,Some(&v));}
            let done=Instant::now();
            record(&mut h_api,ns(done-entry));record(&mut h_queue,ns(entry-scheduled));
            record(&mut h_e2e,ns(done-scheduled));
        }
        let (rss,pss)=memory();let curr=cpu();let now=Instant::now();
        println!("{}",json!({"engine":a[1],"cycle":c,"ops":rate,"cohort_set":COHORT,"renew":COHORT/2,
            "base_write":writes,"base_read":rate-COHORT-COHORT/2-writes,"window_wall_ns":ns(now-prev_window),
            "window_cpu_ns":curr-prev,"elapsed_ns":ns(now-start),"cpu_since_start_ns":curr-cpu_start,
            "rss_kib":rss,"pss_kib":pss,"api_ns":quant(&h_api),"schedule_to_entry_ns":quant(&h_queue),
            "e2e_ns":quant(&h_e2e),"maintenance":maintenance,"midpoint_witness_ns":probe_ns,
            "certify_ns":certify_ns,"validated_base":BASE,"validated_expired":COHORT}));
        io::stdout().flush().unwrap();prev=curr;prev_window=now;
    }
    for(i,version) in versions.iter().enumerate(){s.check(&key(0,i),Some(&val(i,*version)));}
    assert_eq!(s.resident(),BASE);
    println!("{}",json!({"complete":true,"cycles":seconds,"ops":seconds*rate,"final_resident":s.resident(),
        "elapsed_ns":ns(start.elapsed()),"cpu_ns":cpu()-cpu_start,"final_live_validated":BASE}));
}
