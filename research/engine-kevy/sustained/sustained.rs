mod kevy_reference;
mod resources;
use hdrhistogram::Histogram;
use kevy_reference::Kevy;
use nazo_state::Store;
use serde_json::{Value, json};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const KEYS: usize=208_192;
const ANCHORS: usize=256;
const HOT_END: usize=ANCHORS+8192;
const WORKERS: u64=4;
const SLOTS: u64=6000;
const OPS: u64=640;

type Key=[u8;16];
type Bytes=[u8;64];

enum Engine {
    Nazo(Store<Key, Vec<u8>>),
    Kevy(Kevy),
}

impl Engine {
    fn open(name:&str)->Self {
        match name {
            "nazo"=>Self::Nazo(Store::with_shards(KEYS,64)),
            "kevy"=>Self::Kevy(Kevy::memory(64).unwrap()),
            _=>panic!("invalid engine")
        }
    }

    #[inline]
    fn read(&self,k:&Key,value:&Bytes)->bool {
        let check=|got:Option<&[u8]>| {
            if let Some(got)=got {
                assert_eq!(got,value);
                true
            } else {
                false
            }
        };
        match self {
            Self::Nazo(s)=>s.read(k,|v|check(v.map(Vec::as_slice))),
            Self::Kevy(s)=>s.with_value(k,check).unwrap(),
        }
    }

    fn put(&self,k:&Key,value:&Bytes,deadline:Option<Instant>) {
        match (self,deadline) {
            (Self::Nazo(s),None)=>{s.insert(*k,value.to_vec());}
            (Self::Nazo(s),Some(d))=>{s.insert_until(*k,value.to_vec(),d);}
            (Self::Kevy(s),None)=>s.set(k,value).unwrap(),
            (Self::Kevy(s),Some(d))=>{
                let ttl=d.checked_duration_since(Instant::now()).expect("refill before deadline");
                s.set_ttl(k,value,ttl).unwrap();
            }
        }
    }

    fn maintain(&self)->(u64,u64) {
        match self {
            Self::Nazo(s)=>{let v=s.sweep(64); (v.examined as u64,v.removed as u64)}
            Self::Kevy(s)=>{let v=s.maintain(); (v.sampled as u64,v.expired as u64)}
        }
    }
}

struct Data {
    keys:Vec<Key>,
    bytes:Vec<Bytes>,
}
impl Data {
    fn new()->Self {
        let mut keys=Vec::with_capacity(KEYS);
        let mut bytes=Vec::with_capacity(KEYS);
        for ix in 0..KEYS {
            let i=ix as u64;
            let mut key=*b"nazo-key00000000";
            key[8..].copy_from_slice(&i.to_le_bytes());
            let mut r=0x5741524d56414c31^i;
            let mut val=[0;64];
            for chunk in val.chunks_exact_mut(8) {
                chunk.copy_from_slice(&random(&mut r).to_le_bytes());
            }
            val[..8].copy_from_slice(&i.to_le_bytes());
            keys.push(key);
            bytes.push(val);
        }
        Self {keys,bytes}
    }
    fn assert_group(&self,e:&Engine,from:usize,to:usize,wanted:bool) {
        for i in from..to {
            assert_eq!(e.read(&self.keys[i],&self.bytes[i]),wanted,"presence of key {i}");
        }
    }
    fn refill(&self,e:&Engine,deadline:Instant) {
        for i in ANCHORS..HOT_END {
            e.put(&self.keys[i],&self.bytes[i],Some(deadline));
        }
    }
}
fn random(n:&mut u64)->u64 {
    *n=n.wrapping_add(0x9e3779b97f4a7c15);
    let mut v=*n;
    v=(v^(v>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
    v=(v^(v>>27)).wrapping_mul(0x94d049bb133111eb);
    v^(v>>31)
}
fn clock_cpu(clock:libc::clockid_t)->u64 {
    let mut ts=libc::timespec{tv_sec:0,tv_nsec:0};
    assert_eq!(unsafe { libc::clock_gettime(clock,&mut ts) },0);
    (ts.tv_sec as u64)*1_000_000_000+ts.tv_nsec as u64
}
fn elapsed(begin:Instant)->u64 {begin.elapsed().as_nanos() as u64}
fn until(when:Instant) {
    if let Some(delay)=when.checked_duration_since(Instant::now()) {std::thread::sleep(delay);}
}
fn epoch_ms()->u128 {SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()}
fn new_hist()->Histogram<u64> {Histogram::new_with_bounds(1,60_000_000_000,3).unwrap()}
fn stats(h:&Histogram<u64>)->Value {
    let q=|f| (!h.is_empty()).then(||h.value_at_quantile(f));
    json!({"samples":h.len(),"p95_ns":q(0.95),"p99_ns":q(0.99),
           "p999_ns":if h.len()>=100000 {q(0.999)} else {None},
           "max_ns":q(1.0)})
}
struct Reader {
    cycle:u64,
    cpu_ns:u64,
    classes:[u64;3],
    ttl_hit:u64,
    ttl_miss:u64,
    late_slots:u64,
    overruns:u64,
    max_late_ns:u64,
    missed_after_deadline_ns:Option<u64>,
    latency:[Histogram<u64>;2],
}

fn worker(index:u64,n:u64,start:Instant,e:&Engine,d:&Data,tx:mpsc::Sender<Reader>) {
    let mut key_rng=0x57534c5355535431^index;
    let mut sampling_rng=0x4f42534552564552^index;
    for cycle in 0..n {
        let base=start+Duration::from_secs(60*cycle);
        let mut v=Reader{cycle,cpu_ns:0,classes:[0;3],ttl_hit:0,ttl_miss:0,late_slots:0,overruns:0,max_late_ns:0,
                         missed_after_deadline_ns:None,latency:[new_hist(),new_hist()]};
        let cpu=clock_cpu(libc::CLOCK_THREAD_CPUTIME_ID);
        let mut sample_offset=0;
        for slot in 0..SLOTS {
            let at=base+Duration::from_millis(slot*10);
            until(at);
            let began=Instant::now();
            let wake=began.saturating_duration_since(at).as_nanos() as u64;
            if wake>5_000_000 {v.late_slots+=1;}
            v.max_late_ns=v.max_late_ns.max(wake);
            let mut ttl_hit=0;
            let mut ttl_miss=0;
            for op in 0..OPS {
                let class=match (op+index)%20 {0=>0,1|2=>1,_=>2};
                let rand=random(&mut key_rng) as usize;
                let i=match class {
                    0=>HOT_END+rand%(KEYS-HOT_END),
                    1=>rand%ANCHORS,
                    _=>ANCHORS+rand%(HOT_END-ANCHORS)
                };
                if op.is_multiple_of(64) {sample_offset=random(&mut sampling_rng)%64;}
                let before=(op%64 == sample_offset).then(Instant::now);
                let present=e.read(&d.keys[i],&d.bytes[i]);
                if let Some(at)=before {
                    v.latency[usize::from(!present)].record(elapsed(at).max(1)).unwrap();
                }
                v.classes[class]+=1;
                if class!=2 {
                    assert!(present,"non-TTL key disappeared");
                } else if present {
                    ttl_hit+=1;
                } else {
                    ttl_miss+=1;
                }
            }
            let finished=Instant::now();
            let b=began.saturating_duration_since(base).as_millis();
            let f=finished.saturating_duration_since(base).as_millis();
            if f<44_000 || b>=54_500 {
                assert_eq!(ttl_miss,0,"TTL cohort unexpectedly absent outside transition");
            }
            if b>=46_000 && f<53_000 {
                assert_eq!(ttl_hit,0,"expired TTL cohort seen during absence window");
            }
            if ttl_miss>0 && v.missed_after_deadline_ns.is_none() {
                v.missed_after_deadline_ns=Some(began.saturating_duration_since(base).as_nanos() as u64);
            }
            if finished>at+Duration::from_millis(10){v.overruns+=1;}
            v.ttl_hit+=ttl_hit;
            v.ttl_miss+=ttl_miss;
        }
        v.cpu_ns=clock_cpu(libc::CLOCK_THREAD_CPUTIME_ID)-cpu;
        tx.send(v).unwrap();
    }
}
fn fixture(name:&str,e:&Engine,d:&Data) {
    let target=Instant::now()+Duration::from_millis(180);
    d.refill(e,target);
    d.assert_group(e,ANCHORS,HOT_END,true);
    until(target+Duration::from_millis(120));
    d.assert_group(e,ANCHORS,HOT_END,false);
    let mut removed=0;
    for _ in 0..80 {
        removed+=e.maintain().1;
        if removed==8192 {break;}
    }
    assert_eq!(removed,8192);
    d.refill(e,Instant::now()+Duration::from_secs(5));
    d.assert_group(e,ANCHORS,HOT_END,true);
    println!("{}",json!({"kind":"fixture","engine":name,"verified_hot_keys":8192,"removed":removed}));
}

fn main() {
    let args:Vec<_>=std::env::args().collect();
    assert_eq!(args.len(),3);
    let name=&args[1];
    let db=Engine::open(name);
    let data=Data::new();
    if args[2]=="fixture" {
        fixture(name,&db,&data);
        return
    }
    let n:u64=args[2].parse().unwrap();
    assert_eq!(n,60);
    let ticks=resources::ticks_per_second().unwrap();
    let pid=std::process::id();
    let setup_wall=Instant::now();
    let setup_cpu=clock_cpu(libc::CLOCK_PROCESS_CPUTIME_ID);
    let initial=resources::usage(pid,ticks);
    for i in (0..ANCHORS).chain(HOT_END..KEYS) {db.put(&data.keys[i],&data.bytes[i],None);}
    let start=Instant::now()+Duration::from_secs(3);
    data.refill(&db,start+Duration::from_secs(45));
    data.assert_group(&db,0,KEYS,true);
    let setup=json!({"kind":"setup","engine":name,"pid":pid,"parent_epoch_ms":epoch_ms(),
        "planned_epoch_ms":epoch_ms()+start.saturating_duration_since(Instant::now()).as_millis(),
        "keys":KEYS,"setup_wall_ns":elapsed(setup_wall),"setup_cpu_ns":clock_cpu(libc::CLOCK_PROCESS_CPUTIME_ID)-setup_cpu,
        "initial":initial,"loaded":resources::usage(pid,ticks)});
    println!("{setup}");
    let (tx,rx)=mpsc::channel();
    std::thread::scope(|scope| {
        for i in 0..WORKERS {
            let tx=tx.clone();
            let d=&data;
            let b=&db;
            scope.spawn(move ||worker(i,n,start,b,d,tx));
        }
        drop(tx);
        until(start);
        let began_epoch=epoch_ms();
        let cpu=clock_cpu(libc::CLOCK_PROCESS_CPUTIME_ID);
        let mut total_read=0;
        let mut total_reaped=0;
        let mut joint=[new_hist(),new_hist()];
        println!("{}",json!({"kind":"start","engine":name,"pid":pid,"epoch_ms":began_epoch,
            "planned_duration_ns":n*60_000_000_000,"deviation_ns":elapsed(start),
            "resources":resources::usage(pid,ticks)}));
        for cycle in 0..n {
            let base=start+Duration::from_secs(cycle*60);
            let mut maint_calls=0;
            let mut maint_examined=0;
            let mut maint_removed=0;
            let mut maint_cpu=0;
            let mut maint_wall=0;
            let mut cleanup_first_ns=None;
            let mut cleanup_last_ns=None;
            let mut logical_wall=0;
            let mut logical_cpu=0;
            let mut refill_wall=0;
            let mut refill_cpu=0;
            let mut refill_verify_wall=0;
            let mut refill_verify_cpu=0;
            for ms in (0..60_000).step_by(100) {
                let at=base+Duration::from_millis(ms);
                if ms==45_200 {
                    until(base+Duration::from_millis(45_250));
                    let w=Instant::now();
                    let c=clock_cpu(libc::CLOCK_THREAD_CPUTIME_ID);
                    data.assert_group(&db,ANCHORS,HOT_END,false);
                    logical_wall=elapsed(w);
                    logical_cpu=clock_cpu(libc::CLOCK_THREAD_CPUTIME_ID)-c;
                }
                if (45_000..45_300).contains(&ms) {continue;}
                until(at);
                if ms==53_000 {
                    assert_eq!(maint_removed,8192,"reclamation had not reached the fixed cohort before refill");
                    let w=Instant::now();
                    let c=clock_cpu(libc::CLOCK_THREAD_CPUTIME_ID);
                    data.refill(&db,base+Duration::from_secs(105));
                    refill_wall=elapsed(w);
                    refill_cpu=clock_cpu(libc::CLOCK_THREAD_CPUTIME_ID)-c;
                    let w=Instant::now();
                    let c=clock_cpu(libc::CLOCK_THREAD_CPUTIME_ID);
                    data.assert_group(&db,ANCHORS,HOT_END,true);
                    refill_verify_wall=elapsed(w);
                    refill_verify_cpu=clock_cpu(libc::CLOCK_THREAD_CPUTIME_ID)-c;
                    assert!(elapsed(base)<54_500_000_000,"refill missed its cutoff");
                }
                let w=Instant::now();
                let c=clock_cpu(libc::CLOCK_THREAD_CPUTIME_ID);
                let (examined,removed)=db.maintain();
                let duration=elapsed(w);
                maint_cpu+=clock_cpu(libc::CLOCK_THREAD_CPUTIME_ID)-c;
                maint_wall+=duration;
                maint_calls+=1;
                maint_examined+=examined;
                maint_removed+=removed;
                if removed>0 {
                    cleanup_first_ns.get_or_insert(elapsed(base));
                    cleanup_last_ns=Some(elapsed(base));
                }
            }
            let mut lat=[new_hist(),new_hist()];
            let mut classes=[0,0,0];
            let mut reader_cpu=0;
            let mut late=0;
            let mut over=0;
            let mut max_wake=0;
            let mut first=None;
            let mut ttl_hit=0;
            let mut ttl_miss=0;
            for _ in 0..WORKERS {
                let v=rx.recv_timeout(Duration::from_secs(6)).unwrap();
                assert_eq!(v.cycle,cycle);
                for (a,b) in classes.iter_mut().zip(v.classes){*a+=b;}
                for (a,b) in lat.iter_mut().zip(v.latency) {a.add(&b).unwrap();}
                reader_cpu+=v.cpu_ns;
                late+=v.late_slots;
                over+=v.overruns;
                max_wake=max_wake.max(v.max_late_ns);
                if let Some(m)=v.missed_after_deadline_ns {first=Some(first.map_or(m,|f:u64|f.min(m)));}
                ttl_hit+=v.ttl_hit;
                ttl_miss+=v.ttl_miss;
            }
            let operations=classes.iter().sum::<u64>();
            assert_eq!(operations,WORKERS*SLOTS*OPS);
            assert_eq!(classes[2],ttl_hit+ttl_miss);
            assert_eq!(maint_calls,597);
            assert_eq!(maint_removed,8192);
            assert!(first.is_some());
            total_read+=operations;
            total_reaped+=maint_removed;
            for (dest,h) in joint.iter_mut().zip(&lat){dest.add(h).unwrap();}
            let mut agg=lat[0].clone();
            agg.add(&lat[1]).unwrap();
            println!("{}",json!({"kind":"minute","engine":name,"cycle":cycle,"epoch_ms":epoch_ms(),"ops":operations,
                "classes":classes,"hit_ttl":ttl_hit,"miss_ttl":ttl_miss,"first_miss_batch_started_ns":first,
                "reader_cpu_ns":reader_cpu,"late_slots_over_5ms":late,"batch_overruns":over,"max_wake_ns":max_wake,
                "maint_calls":maint_calls,"maint_examined_or_sampled":maint_examined,"reaped":maint_removed,
                "maint_cpu_ns":maint_cpu,"maint_wall_ns":maint_wall,
                "cleanup_first_ns":cleanup_first_ns,"cleanup_last_ns":cleanup_last_ns,
                "logical_wall_ns":logical_wall,"logical_cpu_ns":logical_cpu,"refill_cpu_ns":refill_cpu,
                "refill_wall_ns":refill_wall,"refill_verify_wall_ns":refill_verify_wall,"refill_verify_cpu_ns":refill_verify_cpu,
                "aggregate":stats(&agg),"hit":stats(&lat[0]),"miss":stats(&lat[1]),
                "resources":resources::usage(pid,ticks)}));
        }
        until(start+Duration::from_secs(n*60));
        let measured_wall=elapsed(start);
        let measured_cpu=clock_cpu(libc::CLOCK_PROCESS_CPUTIME_ID)-cpu;
        let end_epoch=epoch_ms();
        let final_loaded=resources::usage(pid,ticks);
        assert!(measured_wall>=n*60_000_000_000);
        assert_eq!(total_read,n*WORKERS*SLOTS*OPS);
        assert_eq!(total_reaped,n*8192);
        data.assert_group(&db,0,KEYS,true);
        let final_after_oracle=resources::usage(pid,ticks);
        let mut total=joint[0].clone();
        total.add(&joint[1]).unwrap();
        for (role,h) in [("aggregate",&total),("hit",&joint[0]),("miss",&joint[1])] {
            let bins:Vec<_>=h.iter_recorded().map(|v|[h.highest_equivalent(v.value_iterated_to()),v.count_at_value()]).collect();
            println!("{}",json!({"kind":"hist","engine":name,"role":role,"summary":stats(h),"buckets":bins}));
        }
        println!("{}",json!({"kind":"end","engine":name,"pid":pid,"epoch_ms":end_epoch,"elapsed_ns":measured_wall,
            "total_process_cpu_ns":measured_cpu,"ops":total_read,"reaped":total_reaped,"final_verified":KEYS,
            "loaded_end":final_loaded,"after_final_oracle":final_after_oracle}));
    });
}
