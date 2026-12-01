#[allow(dead_code)]
#[path="../../../src/commit.rs"]
mod commit;
#[allow(dead_code)]
mod journal;
mod vector;

use crate::commit::Committer;
use crate::journal::Journal;
use kevy_embedded::{AppendFsync,Config,Store as Kevy};
use nazo_state::DurableStore;
use serde_json::{Value,json};
use std::fs::{self,read_to_string};
use std::os::unix::fs::MetadataExt;
use std::path::{Path,PathBuf};
use std::sync::{Barrier,mpsc};
use std::time::{Duration,Instant};

fn cpu()->u64{
    let mut t=std::mem::MaybeUninit::uninit();
    assert_eq!(unsafe{libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,t.as_mut_ptr())},0);
    let t=unsafe{t.assume_init()};
    t.tv_sec as u64*1_000_000_000+t.tv_nsec as u64
}
fn ns(a:Instant)->u64{a.elapsed().as_nanos() as u64}
fn pin(n:usize){
    let mut set:libc::cpu_set_t=unsafe{std::mem::zeroed()};
    unsafe {libc::CPU_SET(n,&mut set);}
    assert_eq!(unsafe{libc::sched_setaffinity(0,std::mem::size_of_val(&set),&set)},0);
}
fn time<T>(f:impl FnOnce()->T)->(T,u64,u64) {
    let t=Instant::now();let c=cpu();
    let v=f();(v,ns(t),cpu()-c)
}
fn memory()->(u64,u64){
    let s=read_to_string("/proc/self/smaps_rollup").unwrap();
    let field=|name|s.lines().find_map(|l|l.strip_prefix(name)).unwrap()
        .split_whitespace().next().unwrap().parse().unwrap();
    (field("Rss:"),field("Pss:"))
}
fn size(p:&Path)->(u64,u64) {
    fs::read_dir(p).unwrap().map(|p|{
        let p=p.unwrap();
        if p.file_type().unwrap().is_dir(){size(&p.path())}else{let m=p.metadata().unwrap();(m.len(),m.blocks()*512)}
    }).fold((0,0),|(a,b),(x,y)|(a+x,b+y))
}
fn value(w:usize,v:u64,n:usize)->Vec<u8>{
    let mut x=vec![(v ^ w as u64) as u8;n];
    x[..8].copy_from_slice(&(w as u64).to_le_bytes());x[8..16].copy_from_slice(&v.to_le_bytes());x
}
fn check(b:&[u8],w:usize,v:u64,size:usize){assert_eq!(b,value(w,v,size));}
fn cut(b:&[u8])->(usize,u64) {
    (u64::from_le_bytes(b[..8].try_into().unwrap()) as usize,u64::from_le_bytes(b[8..16].try_into().unwrap()))
}
enum Engine {
    Raw(Vec<Committer>),
    Nazo(DurableStore<u64,Vec<u8>>),
    Kevy(Kevy),
}
impl Engine {
    fn set(&self,i:usize,v:u64,n:usize){
        let b=value(i,v,n);
        match self {
            Self::Raw(s)=>s[i%s.len()].append(b).unwrap(),
            Self::Nazo(s)=>{drop(s.insert(i as u64,b).unwrap())},
            Self::Kevy(s)=>{assert!(s.set(&(i as u64).to_le_bytes(),&b).unwrap());}
        }
    }
    fn seal(&self,n:usize,workers:usize,ops:u64){
        match self {
            Self::Raw(s)=>{
                for (i,lane) in s.iter().enumerate(){
                    let rows=(i..workers).step_by(s.len()).flat_map(|w|value(w,ops,n)).collect::<Vec<_>>();
                    lane.checkpoint(&rows).unwrap();
                }
            }
            Self::Nazo(s)=>s.checkpoint().unwrap(),
            Self::Kevy(s)=>{s.rewrite_aof().unwrap();}
        }
    }
}
fn reopen_kevy(p:&Path)->Kevy{
    Kevy::open(Config::default().with_shards(256).with_ttl_reaper_manual()
        .with_persist(p).with_appendfsync(AppendFsync::Always).with_auto_aof_rewrite_disabled()).unwrap()
}
fn lane(p:&Path,i:usize)->PathBuf{p.join(format!("lane-{i}"))}
fn open(p:&Path,kind:&str,lanes:usize)->Engine {
    match kind {
        "raw"=>Engine::Raw((0..lanes).map(|i|Committer::new(Journal::open(&lane(p,i), |_|Ok(())).unwrap())).collect()),
        "af3"=>Engine::Nazo(DurableStore::open(p).unwrap()),
        "kevy"=>Engine::Kevy(reopen_kevy(p)),
        _=>panic!("unknown control"),
    }
}
fn recover(root:&Path,kind:&str,lanes:usize,n:usize,workers:usize,lo:u64,hi:u64,tail_ops:bool)->usize {
    match kind{
        "raw"=>{
            let mut seen=vec![None;workers];
            let mut frames=0;
            for i in 0..lanes {
                drop(Journal::open(&lane(root,i),|record| {
                    assert_eq!(record.len()%n,0);
                    for b in record.chunks_exact(n) {
                        let (w,v)=cut(b);
                        assert_eq!(w%lanes,i);
                        if let Some(prev)=seen[w] {assert_eq!(prev+1,v);}
                        check(b,w,v,n);seen[w]=Some(v);
                    }
                    frames+=1;
                    Ok(())
                }).unwrap());
            }
            assert!(seen.iter().all(|x|x.is_some_and(|v|(lo..=hi).contains(&v))));
            if tail_ops{assert_eq!(frames,(hi-lo) as usize*workers+lanes);}
            frames
        }
        "af3"=>{
            let s=DurableStore::<u64,Vec<u8>>::open(root).unwrap();
            for i in 0..workers{s.read(&(i as u64),|b|check(b.unwrap(),i,hi,n)).unwrap();}
            workers
        }
        "kevy"=>{
            let s=reopen_kevy(root);
            for i in 0..workers{s.get_with(&(i as u64).to_le_bytes(),|b|check(b.unwrap(),i,hi,n)).unwrap();}
            workers
        }
        _=>unreachable!(),
    }
}
fn phase(e:&Engine,cpus:&[usize],n:usize,from:u64,to:u64)->Value{
    let barrier=Barrier::new(cpus.len()+1);
    let (s,r)=mpsc::channel();
    let mut peak=memory();
    let wall=std::thread::scope(|scope|{
        for (i,&cp) in cpus.iter().enumerate(){
            let b=&barrier;let s=s.clone();
            scope.spawn(move||{
                pin(cp);b.wait();
                let mut sample=Vec::with_capacity((to-from+1) as usize);
                for v in from..=to{
                    let t=Instant::now();e.set(i,v,n);sample.push(ns(t));
                }
                s.send(sample).unwrap();
            });
        }
        drop(s);
        let t=Instant::now();let c=cpu();
        barrier.wait();
        let mut samples=Vec::new();
        for _ in cpus {
            loop {
                match r.recv_timeout(Duration::from_millis(50)){
                    Ok(mut v)=>{samples.append(&mut v);break;}
                    Err(mpsc::RecvTimeoutError::Timeout)=>{
                        let m=memory();peak.0=peak.0.max(m.0);peak.1=peak.1.max(m.1);
                    }
                    Err(_)=>panic!("worker failed"),
                }
            }
        }
        let timing=(ns(t),cpu()-c);
        let m=memory();peak.0=peak.0.max(m.0);peak.1=peak.1.max(m.1);
        samples.sort_unstable();
        let select=|k:usize|samples[(samples.len()*k).div_ceil(1000)-1];
        json!({"n":samples.len(),"wall":timing.0,"cpu":timing.1,"p95":select(950),"p99":select(990),
            "p999_diagnostic":select(999),"rss_kib":peak.0,"pss_kib":peak.1})
    });
    wall
}
fn main(){
    let a:Vec<_>=std::env::args().collect();
    let cmd=&a[1];let kind=&a[2];let root=Path::new(&a[3]);
    let lanes=a[4].parse().unwrap();let n:usize=a[5].parse().unwrap();let ops:u64=a[6].parse().unwrap();
    let cpus:Vec<usize>=a[7].split(',').map(|a|a.parse().unwrap()).collect();
    pin(a[8].parse().unwrap());
    fs::create_dir_all(root).unwrap();
    if cmd=="seed" {
        open(root,kind,lanes).set(0,1,n);
        println!("ack 1");return;
    }
    if cmd=="update" {
        open(root,kind,lanes).set(0,2,n);
        println!("ack 2");return;
    }
    if cmd=="inspect" {
        let mut seen=0;
        match Journal::open(&lane(root,0),|b|{let (w,v)=cut(b);check(b,w,v,n);seen=v;Ok(())}) {
            Ok(_) => println!("recovered {seen}"),
            Err(e)=>println!("{:?}: {e}",e.kind()),
        }
        return;
    }
    let (e,open_ns,open_cpu)=time(||open(root,kind,lanes));
    let a=phase(&e,&cpus,n,1,ops);
    let before=size(root);
    let ((),gc_ns,gc_cpu)=time(|| e.seal(n,cpus.len(),ops));
    let after=size(root);
    let b=phase(&e,&cpus,n,ops+1,2*ops);
    let end=size(root);
    drop(e);
    let (frames,reopen_ns,reopen_cpu)=time(||recover(root,kind,lanes,n,cpus.len(),ops,2*ops,true));
    println!("{}",json!({"first":a,"second":b,"open_ns":open_ns,"open_cpu":open_cpu,"before":before,"after":after,
        "end":end,"gc_ns":gc_ns,"gc_cpu":gc_cpu,"reopen_ns":reopen_ns,"reopen_cpu":reopen_cpu,"verified":cpus.len(),"frames":frames}));
}
