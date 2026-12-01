use nazo_local_durability::{DurableStore as Candidate, Layout};
use nazo_state::DurableStore as Baseline;
use std::fs;
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::time::Instant;
use serde_json::json;

type Key = u64;
type Value = Vec<u8>;

enum Store {
    Candidate(Candidate<Key, Value>),
    Baseline(Baseline<Key, Value>),
}

impl Store {
    fn open(arm:&str,p:&Path)->Self {
        if arm=="local4" {
            Self::Candidate(Candidate::open_layout(p,256,Layout {
                lanes:4, bytes_per_lane:24*1024*1024,witnesses_per_lane:8192,preinitialize:true,
            }).unwrap())
        } else {
            assert_eq!(arm,"af3");
            Self::Baseline(Baseline::open(p).unwrap())
        }
    }
    fn write(&self,k:Key,v:Value) {
        match self {
            Self::Candidate(s)=>drop(s.insert(k,v).unwrap()),
            Self::Baseline(s)=>drop(s.insert(k,v).unwrap()),
        }
    }
    fn checkpoint(&self) {
        match self {
            Self::Candidate(s)=>s.checkpoint().unwrap(),
            Self::Baseline(s)=>s.checkpoint().unwrap(),
        }
    }
    fn check(&self,k:Key,n:u64) {
        let oracle=|v:Option<&Value>|v.is_some_and(|value|*value==payload(k,n));
        assert!(match self {
            Self::Candidate(s)=>s.read(&k,oracle).unwrap(),
            Self::Baseline(s)=>s.read(&k,oracle).unwrap(),
        });
    }
    fn recovery(&self)->serde_json::Value {
        if let Self::Candidate(s)=self {
            let c=s.counters();
            json!([c.recovery_snapshot_bytes,c.recovery_witness_bytes,c.recovery_payload_bytes,c.recovery_frames])
        } else { serde_json::Value::Null }
    }
}

fn payload(k:Key,n:u64)->Value {
    let mut data=vec![(k^n) as u8;4096];
    data[..8].copy_from_slice(&k.to_le_bytes());
    data[8..16].copy_from_slice(&n.to_le_bytes());
    data
}

fn evict(root:&Path) {
    for p in fs::read_dir(root).unwrap() {
        let f=fs::File::open(p.unwrap().path()).unwrap();
        assert_eq!(unsafe { libc::posix_fadvise(f.as_raw_fd(),0,0,libc::POSIX_FADV_DONTNEED) },0);
    }
}

fn cpu()->u64 {
    let mut c=std::mem::MaybeUninit::<libc::timespec>::uninit();
    assert_eq!(unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,c.as_mut_ptr()) },0);
    let c=unsafe { c.assume_init() };
    c.tv_sec as u64*1_000_000_000+c.tv_nsec as u64
}

fn main() {
    let a:Vec<_>=std::env::args().collect();
    let root=Path::new(&a[2]);
    let n:u64=a[3].parse().unwrap();
    let db=Store::open(&a[1],root);
    let mut current=[0;256];
    for k in 0..256 {db.write(k,payload(k,0));}
    db.checkpoint();
    for i in 1..=n {
        let k=(i.wrapping_mul(53)%256) as usize;
        db.write(k as u64,payload(k as u64,i));
        current[k]=i;
    }
    drop(db);
    evict(root);
    let mut results=Vec::new();
    for mode in ["advise_drop","warm"] {
        let c=cpu();
        let t=Instant::now();
        let db=Store::open(&a[1],root);
        let open=t.elapsed().as_nanos() as u64;
        let used=cpu()-c;
        let t=Instant::now();
        for (k,v) in current.iter().copied().enumerate() { db.check(k as u64,v); }
        results.push(json!({"cache":mode,"open_ns":open,"cpu_ns":used,"audit_ns":t.elapsed().as_nanos() as u64,
            "recovery":db.recovery(),"verified":current.len()}));
    }
    println!("{}",json!({"engine":a[1],"recent":n,"rows":results}));
}
