use hdrhistogram::Histogram;
use nazo_state::{Store, SweepStats};
use serde_json::{Value, json};
use std::hint::black_box;
use std::sync::{Barrier, atomic::{AtomicUsize, Ordering::Release, Ordering::Acquire}};
use std::time::{Duration, Instant};

const N: u64 = 208_192;
const READERS: usize = 4;
const SAMPLES: usize = 25_000;
const ANCHORS: u64 = 256;
type Db = Store<[u8;16], Vec<u8>>;

#[cfg(sweep_alloc)]
mod count {
    use std::alloc::{GlobalAlloc, System, Layout};
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    pub struct Counting;
    #[global_allocator]
    static ALLOCATOR:Counting=Counting;
    // alloc calls, alloc bytes, realloc calls, reallocated-to bytes, free calls.
    static C:[AtomicUsize;5]=[const { AtomicUsize::new(0) };5];
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self,l:Layout)->*mut u8 {
            C[0].fetch_add(1,SeqCst);
            C[1].fetch_add(l.size(),SeqCst);
            unsafe{System.alloc(l)}
        }
        unsafe fn realloc(&self,p:*mut u8,l:Layout,n:usize)->*mut u8 {
            C[2].fetch_add(1,SeqCst);
            C[3].fetch_add(n,SeqCst);
            unsafe{System.realloc(p,l,n)}
        }
        unsafe fn dealloc(&self,p:*mut u8,l:Layout) {
            C[4].fetch_add(1,SeqCst);
            unsafe{System.dealloc(p,l)}
        }
    }
    pub fn snapshot()->[usize;5] { std::array::from_fn(|i| C[i].load(SeqCst)) }
}

#[cfg(not(sweep_alloc))]
mod count {
    pub fn snapshot()->[usize;5] { [0;5] }
}

fn cpu(clock: libc::clockid_t) -> u64 {
    let mut out = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    assert_eq!(unsafe { libc::clock_gettime(clock,&mut out) },0);
    (out.tv_sec as u64)*1_000_000_000 + out.tv_nsec as u64
}
fn resource() -> Value {
    let status=std::fs::read_to_string("/proc/self/status").unwrap();
    let roll=std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    fn get(text:&str,label:&str)->u64 {
        text.lines().find_map(|l| l.strip_prefix(label)).unwrap().split_whitespace().next().unwrap().parse().unwrap()
    }
    json!({"rss_kib":get(&status,"VmRSS:"),"pss_kib":get(&roll,"Pss:"),"vmhwm_kib":get(&status,"VmHWM:")})
}
fn key(i:u64)->[u8;16] {
    let mut out=*b"nazo-key00000000";
    out[8..].copy_from_slice(&i.to_le_bytes());
    out
}
fn fill(db:&Db,mode:&str)->(u64,bool) {
    let past = Instant::now()-Duration::from_secs(1);
    let future=Instant::now()+Duration::from_secs(90);
    let mut expired=0;
    for i in 0..N {
        let v = vec![i as u8;64];
        if (matches!(mode,"dense"|"dense_read") && (mode!="dense_read" || i>=ANCHORS))
            || (mode=="sparse" && i.is_multiple_of(100))
        {
            assert!(db.insert_until(key(i),v,past).is_none());
            expired+=1;
        } else if mode=="stale" {
            if i==0 {
                assert!(db.insert_until(key(i),v,past).is_none());
                // The lower bound may be early after replacement, but no entry is due.
                assert!(db.insert_until(key(i),vec![0;64],future).is_none());
            } else {
                assert!(db.insert_until(key(i),v,future).is_none());
            }
        } else {
            assert!(db.insert(key(i),v).is_none());
        }
    }
    (expired,mode=="stale")
}

struct Measured {
    actual: SweepStats,
    allocations: [usize;5],
    begin_ns: u64,
    end_ns: u64,
    thread_cpu_ns: u64,
    process_cpu_ns: u64,
}
fn measured(db:&Db,shards:usize,calls:usize,origin:Instant)->Measured {
    let start=cpu(libc::CLOCK_THREAD_CPUTIME_ID);
    let all_start=cpu(libc::CLOCK_PROCESS_CPUTIME_ID);
    let begin_ns=origin.elapsed().as_nanos() as u64;
    let alloc = count::snapshot();
    let mut actual=SweepStats::default();
    for _ in 0..calls {
        let v=black_box(db.sweep(shards));
        actual.shards+=v.shards;
        actual.examined+=v.examined;
        actual.removed+=v.removed;
    }
    let observed=count::snapshot();
    let end_ns=origin.elapsed().as_nanos() as u64;
    let process_cpu_ns=cpu(libc::CLOCK_PROCESS_CPUTIME_ID)-all_start;
    let thread_cpu_ns=cpu(libc::CLOCK_THREAD_CPUTIME_ID)-start;
    Measured {actual,allocations:std::array::from_fn(|i| observed[i]-alloc[i]),begin_ns,end_ns,thread_cpu_ns,process_cpu_ns}
}

fn contend(db:&Db,origin:Instant)->(Measured,Value) {
    let prepared=AtomicUsize::new(0);
    let start=Barrier::new(READERS+1);
    std::thread::scope(|scope| {
        let mut joins=Vec::new();
        for reader in 0..READERS {
            let prepared=&prepared;
            let start=&start;
            joins.push(scope.spawn(move || {
                let mut data = Vec::with_capacity(SAMPLES);
                start.wait();
                for i in 0..SAMPLES {
                    let k=(i as u64*17+reader as u64*7)%ANCHORS;
                    let t=origin.elapsed().as_nanos() as u64;
                    let v=db.read(&key(k),|v| v.unwrap()[0]);
                    let finished=origin.elapsed().as_nanos() as u64;
                    assert_eq!(v,k as u8);
                    data.push((t,finished));
                    if i==2047 {
                        prepared.fetch_add(1,Release);
                    }
                }
                data
            }));
        }
        start.wait();
        while prepared.load(Acquire)!=READERS {
            std::hint::spin_loop();
        }
        let meas=measured(db,1,1,origin);
        let mut all=Histogram::<u64>::new_with_bounds(1,60_000_000_000,3).unwrap();
        let mut overlap=0usize;
        let mut overlap_max=0;
        let mut caller_max=Vec::new();
        for handle in joins {
            let mut max=0;
            for (entered,finished) in handle.join().unwrap() {
                let ns=(finished-entered).max(1);
                all.record(ns).unwrap();
                if entered<meas.end_ns && finished>meas.begin_ns {
                    overlap+=1;
                    max=max.max(ns);
                }
            }
            overlap_max=overlap_max.max(max);
            caller_max.push(max);
        }
        assert!(overlap>=READERS);
        let telemetry=json!({"samples":all.len(),"p95_ns":all.value_at_quantile(0.95),"p99_ns":all.value_at_quantile(0.99),
            "p999_ns":all.value_at_quantile(0.999),"max_ns":all.max(),"api_overlap_count":overlap,
            "api_overlap_max_ns":overlap_max,"api_overlap_caller_max_ns":caller_max});
        (meas,telemetry)
    })
}
fn main() {
    let kind=std::env::args().nth(1).unwrap();
    assert!(["none","stale","sparse","dense","dense_read"].contains(&kind.as_str()));
    let watchers=kind=="dense_read";
    assert!(!(watchers && cfg!(sweep_alloc)));
    let shards=if watchers {1} else {64};
    let calls=if kind=="none" {4096} else {1};
    let db=Db::with_shards(N as usize,shards);
    let (expired,stale)=fill(&db,&kind);
    assert_eq!(db.resident_len(),N as usize);
    let before=resource();
    let origin=Instant::now();
    let (m,read)=if watchers { contend(&db,origin) } else { (measured(&db,shards,calls,origin),Value::Null) };
    let after=resource();
    assert_eq!(m.actual.shards,shards*calls);
    assert_eq!(m.actual.removed,expired as usize);
    assert_eq!(db.resident_len(),(N-expired) as usize);
    match kind.as_str() {
        "none" => assert_eq!(m.actual.examined,0),
        "stale"|"dense"|"dense_read" => assert_eq!(m.actual.examined,N as usize),
        _ => assert!(m.actual.examined>=expired as usize && m.actual.examined<=N as usize),
    }
    if stale {
        let next=db.sweep(shards);
        assert_eq!((next.examined,next.removed),(0,0));
    }
    for i in 0..N {
        let due = (matches!(kind.as_str(),"dense"|"dense_read") && (!watchers || i>=ANCHORS))
            || (kind=="sparse"&&i.is_multiple_of(100));
        db.read(&key(i),|got| {
            if due { assert!(got.is_none()); }
            else { assert!(got.is_some_and(|v| v.len()==64&&v.iter().all(|x|*x==i as u8))); }
        });
    }
    println!("{}",json!({"case":kind,"observer":if cfg!(sweep_alloc){"allocator"}else{"plain"},
        "shards":shards,"calls":calls,"keys":N,"examined":m.actual.examined,"removed":m.actual.removed,
        "live":N-expired,"verified_keys":N,"wall_ns":m.end_ns-m.begin_ns,
        "thread_cpu_ns":m.thread_cpu_ns,"process_cpu_ns":m.process_cpu_ns,"allocations":m.allocations,
        "resources_before":before,"resources_after":after,"read":read}));
}
