use nazo_split_eof::DurableStore;
use serde_json::{Value, json};
use std::fs::read_to_string;
use std::path::Path;
use std::sync::{Barrier, mpsc};
use std::time::{Duration, Instant};

type Db = DurableStore<u64, Vec<u8>>;

fn cpu_clock() -> u64 {
    let mut t = std::mem::MaybeUninit::<libc::timespec>::uninit();
    assert_eq!(unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, t.as_mut_ptr()) }, 0);
    let t = unsafe { t.assume_init() };
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

fn pin(cpu: usize) {
    let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    unsafe { libc::CPU_SET(cpu, &mut set) };
    assert_eq!(unsafe { libc::sched_setaffinity(0, std::mem::size_of_val(&set), &set) }, 0);
}

fn ns(t: Instant) -> u64 { t.elapsed().as_nanos() as u64 }

fn memory() -> (u64,u64) {
    let s = read_to_string("/proc/self/smaps_rollup").unwrap();
    let mut a = (0,0);
    for l in s.lines() {
        if let Some(v)=l.strip_prefix("Rss:") { a.0=v.split_whitespace().next().unwrap().parse().unwrap(); }
        if let Some(v)=l.strip_prefix("Pss:") { a.1=v.split_whitespace().next().unwrap().parse().unwrap(); }
    }
    a
}

fn bytes(k: usize, v: u64, n: usize) -> Vec<u8> {
    let mut data=vec![(v.rotate_left(3) ^ k as u64) as u8;n];
    data[..8].copy_from_slice(&(k as u64).to_le_bytes());
    data[8..16].copy_from_slice(&v.to_le_bytes());
    data
}

fn random(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9e3779b97f4a7c15);
    let r=(*x^(*x>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let r=(r^(r>>27)).wrapping_mul(0x94d049bb133111eb);
    r^(r>>31)
}

fn digest(versions: &[u64;256]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for v in versions {h.update(&v.to_le_bytes());}
    h.finalize()
}

fn audit(db: &Db, versions:&[u64;256], size:usize) {
    for (k,&v) in versions.iter().enumerate() {
        let exp=bytes(k,v,size);
        assert!(db.read(&(k as u64),|x|x==Some(&exp)).unwrap());
    }
}

struct Work<'a> {
    cores:&'a [usize],
    size:usize,
    n:usize,
    pct_write:u64,
    seed:u64,
}

fn window(db: &Db,w:Work<'_>,versions:&mut [u64;256], samples:&mut Vec<(bool,u64)>) -> Value {
    let worker_count=w.cores.len();
    assert!(256%worker_count==0 && w.n%worker_count==0);
    let go=Barrier::new(worker_count+1);
    let (send,recv)=mpsc::channel();
    let mut peak=memory();

    // Derive fixed per-thread traces and exact oracle outside the timed region.
    let commands:Vec<_>=(0..worker_count).map(|i|{
        let mut state=w.seed ^ i as u64;
        (0..w.n/worker_count).map(|_|{
            let key=(random(&mut state) as usize%(256/worker_count))*worker_count+i;
            let write=random(&mut state)%100<w.pct_write;
            if write {versions[key]+=1;}
            (key,write,versions[key])
        }).collect::<Vec<_>>()
    }).collect();
    let mutations=commands.iter().flatten().filter(|(_,write,_)|*write).count();
    let (wall,cpu)=std::thread::scope(|scope|{
        for (i,list) in commands.into_iter().enumerate() {
            let sender=send.clone();
            let go=&go;
            scope.spawn(move || {
                pin(w.cores[i]);
                go.wait();
                let mut times=Vec::with_capacity(list.len());
                for (key,write,version) in list {
                    let started=Instant::now();
                    if write {
                        let old=db.insert(key as u64,bytes(key,version,w.size)).unwrap();
                        assert!(old.is_some());
                    } else {
                        assert!(db.read(&(key as u64),|v|v.is_some_and(|x|
                            x.len()==w.size && x[..8]==(key as u64).to_le_bytes() &&
                            x[8..16]==version.to_le_bytes())).unwrap());
                    }
                    times.push((write,ns(started)));
                }
                sender.send(times).unwrap();
            });
        }
        drop(send);
        let t=Instant::now();let c=cpu_clock();
        go.wait();
        for _ in 0..worker_count {
            loop {
                match recv.recv_timeout(Duration::from_millis(50)) {
                    Ok(v)=>{samples.extend(v);break;},
                    Err(mpsc::RecvTimeoutError::Timeout)=>{
                        let m=memory(); peak.0=peak.0.max(m.0);peak.1=peak.1.max(m.1);
                    }
                    Err(e)=>panic!("worker failed: {e}"),
                }
            }
        }
        (ns(t), cpu_clock()-c)
    });
    let m=memory();peak.0=peak.0.max(m.0);peak.1=peak.1.max(m.1);
    json!({"ops":w.n,"writes":mutations,"wall_ns":wall,"cpu_ns":cpu,"rss_kib":peak.0,"pss_kib":peak.1,"oracle":digest(versions)})
}

fn time_io<V>(action:impl FnOnce()->V)->(V,u64,u64) {
    let t=Instant::now();let c=cpu_clock();
    let v=action(); (v,ns(t),cpu_clock()-c)
}

fn latency(mut xs:Vec<u64>)->Value {
    xs.sort_unstable();
    let read=|q:usize| xs.get((xs.len()*q).div_ceil(1000)-1).copied();
    json!({"n":xs.len(),"p95_ns":read(950),"p99_ns":read(990),
        "p999_ns":if xs.len()>=100000 {read(999)} else {None}})
}

fn main(){
    let a:Vec<_>=std::env::args().collect();
    let root=Path::new(&a[1]);
    let cpus:Vec<_>=a[2].split(',').map(|n|n.parse().unwrap()).collect();
    pin(a[3].parse().unwrap());
    let size=4096;
    let (db,open_ns,open_cpu_ns)=time_io(||Db::open(root).unwrap());
    let ((),init_ns,init_cpu_ns)=time_io(||{
        for k in 0..256 {db.insert(k as u64,bytes(k,0,size)).unwrap();}
    });
    let mut versions=[0;256];
    let mut samples=Vec::with_capacity(102400);
    let mut windows=Vec::new();
    let mut rotations=Vec::new();
    for i in 0..25 {
        windows.push(window(&db,Work{cores:&cpus,size,n:4096,pct_write:20,seed:0x719e874+i},&mut versions,&mut samples));
        if i<24 {
            let ((),wall_ns,cpu_ns)=time_io(||db.checkpoint().unwrap());
            rotations.push(json!({"wall_ns":wall_ns,"cpu_ns":cpu_ns}));
        }
    }
    assert_eq!(samples.len(),102400);
    audit(&db,&versions,size);
    drop(db);
    let (db,reopen_ns,reopen_cpu_ns)=time_io(||Db::open(root).unwrap());
    audit(&db,&versions,size);
    let all=latency(samples.iter().map(|p|p.1).collect());
    let writes=latency(samples.iter().filter(|p|p.0).map(|p|p.1).collect());
    let reads=latency(samples.iter().filter(|p|!p.0).map(|p|p.1).collect());
    println!("{}",json!({"all":all,"writes":writes,"reads":reads,"windows":windows,"rotations":rotations,
        "open_ns":open_ns,"open_cpu_ns":open_cpu_ns,"init_ns":init_ns,"init_cpu_ns":init_cpu_ns,
        "reopen_ns":reopen_ns,"reopen_cpu_ns":reopen_cpu_ns,"verified":256,"oracle":digest(&versions)}));
}
