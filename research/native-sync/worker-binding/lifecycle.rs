use kevy_embedded::{AppendFsync, Config, Store as Kevy};
use nazo_state::DurableStore;
use serde_json::{Value, json};
use std::{fs, path::{Path,PathBuf}, time::Instant};
type Nazo=DurableStore<[u8;16],Vec<u8>>;

enum Engine {
    Nazo(Nazo),
    Kevy(Kevy),
}
impl Engine {
    fn open(path:&Path,mode:&str)->Self {
        match mode {
            "plain"=>Self::Nazo(Nazo::open_with_shards(path,256).unwrap()),
            "worker"=>Self::Nazo(Nazo::open_partitioned_with_shards(path,256).unwrap()),
            "kevy"=>Self::Kevy(Kevy::open(Config::default().with_shards(256).with_ttl_reaper_manual()
                .with_persist(path).with_appendfsync(AppendFsync::Always)).unwrap()),
            _=>panic!("unknown mode"),
        }
    }
    fn put(&self,key:u64,value:u8) {
        let k=bytes(key);
        let v=vec![value;4096];
        match self {
            Self::Nazo(s)=>drop(s.insert(k,v).unwrap()),
            Self::Kevy(s)=>assert!(s.set(&k,&v).unwrap()),
        }
    }
    fn verify(&self,key:u64,value:u8) {
        let check=|v:&[u8]| assert!(v.len()==4096 && v.iter().all(|&b| b==value));
        match self {
            Self::Nazo(s)=>s.read(&bytes(key),|v| check(v.unwrap())).unwrap(),
            Self::Kevy(s)=>s.get_with(&bytes(key),|v|check(v.unwrap())).unwrap(),
        }
    }
    fn checkpoint(&self) {
        match self {
            Self::Nazo(s)=>s.checkpoint().unwrap(),
            Self::Kevy(s)=>assert!(s.save_snapshot().unwrap()),
        }
    }
}

fn bytes(i:u64)->[u8;16] {
    let mut k=[0u8;16];
    k[..8].copy_from_slice(&i.to_le_bytes());
    k
}

fn cpu()->u64 {
    let mut t=libc::timespec{tv_sec:0,tv_nsec:0};
    assert_eq!(unsafe{libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut t)},0);
    t.tv_sec as u64*1_000_000_000+t.tv_nsec as u64
}
fn time<T>(r:impl FnOnce()->T)->(T,Value) {
    let start=Instant::now();
    let c0=cpu();
    let r=r();
    let c=cpu()-c0;
    (r,json!({"wall_ns":start.elapsed().as_nanos() as u64,"cpu_ns":c}))
}
fn size(root:&Path)->(u64,u64) {
    let mut result=(0,0);
    for e in fs::read_dir(root).unwrap() {
        let e=e.unwrap();
        let m=e.metadata().unwrap();
        let add=if m.is_dir(){size(&e.path())} else {(m.len(),1)};
        result.0+=add.0;
        result.1+=add.1;
    }
    result
}

fn main() {
    let mut args=std::env::args_os().skip(1);
    let path=PathBuf::from(args.next().unwrap());
    let mode=args.next().unwrap().into_string().unwrap();
    let (e,open)=time(||Engine::open(&path,&mode));
    let (_,fill)=time(||for i in 0..512{e.put(i,0);});
    let mut cycles=Vec::new();
    for version in 1..=3u8 {
        let (_,overwrites)=time(||for i in 0..512 {e.put(i,version);});
        let before=size(&path);
        let (_,checkpoint)=time(|| e.checkpoint());
        cycles.push(json!({"version":version,"overwrites":overwrites,"checkpoint":checkpoint,
            "before_bytes_files":before,"after_bytes_files":size(&path)}));
    }
    let (_,suffix)=time(|| for i in 0..64 {e.put(i,4);});
    let last=size(&path);
    let (_,close)=time(||drop(e));
    let (e,reopen)=time(||Engine::open(&path,&mode));
    let (_,verify)=time(||for i in 0..512 {e.verify(i,if i<64 {4}else{3});});
    drop(e);
    fs::remove_dir_all(&path).unwrap();
    println!("{}",json!({"mode":mode,"open":open,"fill":fill,"cycles":cycles,"suffix":suffix,
        "before_reopen_bytes_files":last,"close":close,"reopen":reopen,"verify":verify,"verified_keys":512}));
}

