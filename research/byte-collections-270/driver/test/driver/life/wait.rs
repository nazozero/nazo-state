use nazo_state::sharded_bytes::{Engine,WriteError};
use kevy_embedded::{Store as Kevy,Config as KC,AppendFsync};
use std::{fs,path::Path,sync::Barrier,thread,time::Instant};
use hdrhistogram::Histogram;
enum Db{N(Engine),K(Kevy)}
fn open(path:&Path,n:usize,k:bool,sync:bool)->Db{
    if k {Db::K(Kevy::open(KC::default().with_shards(n).with_ttl_reaper_manual().with_persist(path).with_appendfsync(if sync{AppendFsync::Always}else{AppendFsync::No})).unwrap())}
    else {assert_eq!(n,8);Db::N(nazo_state::sharded_bytes::open(path).unwrap())}
}
fn put(db:&Db,k:&[u8],v:&[u8],sync:bool)->u64{
    match db{
        Db::N(s)=>{let full=0;s.put(k.to_vec(),v.to_vec()).unwrap(); if sync{s.flush_shard(s.shard_for(k)).unwrap();}full},
        Db::K(s)=>{s.set(k,v).unwrap();0}
    }
}
fn flush(db:&Db,n:usize){match db{Db::K(s)=>s.fsync_aof().unwrap(),Db::N(s)=>{thread::scope(|sc|{
    for i in 0..n{sc.spawn(move||s.flush_shard(i).unwrap());}
});}}}
fn cpu()->u64{let mut v=libc::timespec{tv_sec:0,tv_nsec:0};unsafe{assert_eq!(libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut v),0)};v.tv_sec as u64*1000000000+v.tv_nsec as u64}
fn memory()->(u64,u64){let t=fs::read_to_string("/proc/self/smaps_rollup").unwrap();let get=|field:&str|->u64{t.lines().find_map(|l|l.strip_prefix(field)).unwrap().split_whitespace().next().unwrap().parse().unwrap()};(get("Rss:"),get("Pss:"))}
fn mix(mut x:u64)->u64 {x^=x>>30;x=x.wrapping_mul(0xbf58476d1ce4e5b9);x^=x>>27;x=x.wrapping_mul(0x94d049bb133111eb);x^(x>>31)}
fn key(id:usize,seed:u64)->[u8;16]{let mut k=[0u8;16];k[..8].copy_from_slice(&mix(id as u64^seed).to_le_bytes());k[8..].copy_from_slice(&(id as u64).to_le_bytes());k}
fn main(){
    let a:Vec<_>=std::env::args().collect();let is_k=a[1]=="kevy";let n=a[2].parse().unwrap();let threads:usize=a[3].parse().unwrap();
    let width:usize=a[4].parse().unwrap();let sync=a[5]=="ack";let evolving=a[6]=="evolving";let hot=a[6]=="hot"||evolving;let timed=a[7]=="timed";
    let total:usize=a[8].parse().unwrap();let seed:u64=a[9].parse().unwrap();let dir=Path::new(&a[10]);let keys=if hot{1}else{128};
    let values:Vec<_>=(0..256).map(|i|(0..width).map(|j|mix(seed^(i*width+j) as u64)as u8).collect::<Vec<_>>()).collect();
    let db=open(dir,n,is_k,sync);for i in 0..keys{put(&db,&key(i,seed),&values[0],false);}flush(&db,n);
    let start=Barrier::new(threads+1);let end=Barrier::new(threads+1);
    let (wall,admit,cs,sampled,retries)=thread::scope(|sc|{
        let mut jobs=vec![];
        for id in 0..threads{let (start,end,db,values)=(&start,&end,&db,&values);jobs.push(sc.spawn(move||{
            let mut h=Histogram::<u64>::new(3).unwrap();let mut full=0;start.wait();
            for j in 0..total/threads{let slot=if hot{0}else{id*(keys/threads)+j%(keys/threads)};
                let version=if evolving{1+(j*threads+id)%255}else if hot{1}else{(1+j+id)%256};let k=key(slot,seed);
                let t=timed.then(Instant::now);full+=put(db,&k,&values[version],sync);
                if let Some(t)=t{h.record((t.elapsed().as_nanos()as u64).max(1)).unwrap();}
            }end.wait();(h,full)
        }));}
        let c=cpu();let t=Instant::now();start.wait();end.wait();let admit=t.elapsed().as_nanos()as u64;
        if !sync{flush(&db,n);}let wall=t.elapsed().as_nanos()as u64;let cs=cpu()-c;
        let mut h=Histogram::new(3).unwrap();let mut full=0;for j in jobs{let (s,v)=j.join().unwrap();h.add(&s).unwrap();full+=v;}(wall,admit,cs,h,full)
    });
    let(rss,pss)=memory();
    fn close(db:Db){match db{Db::N(s)=>s.close().unwrap(),Db::K(s)=>drop(s)}}
    close(db);let r=Instant::now();let db=open(dir,n,is_k,sync);let reopen=r.elapsed().as_micros();
    for i in 0..keys{let version=if hot{1}else{let span=keys/threads; let off=i%span;let last=(total/threads-1-off)/span*span+off;(1+last+i/span)%256};
        let k=key(i,seed);if evolving {let valid=|b:Option<&[u8]>|assert!((0..threads).any(|id|b==Some(values[1+((total/threads-1)*threads+id)%255].as_slice())));match &db{Db::N(s)=>s.read(&k,valid),Db::K(s)=>s.get_with(&k,valid).unwrap()};continue;} match &db{Db::N(s)=>s.read(&k,|b|assert_eq!(b,Some(values[version].as_slice()))),Db::K(s)=>s.get_with(&k,|b|assert_eq!(b,Some(values[version].as_slice()))).unwrap()};}
    close(db);if !is_k{assert!(dir.join("state.wal").is_dir());for i in 0..n{let sub=dir.join(format!("shard_{i}"));assert!(sub.join("snapshot.bin").is_file());assert!(sub.join("wal_0.log").is_file()||sub.join("wal_1.log").is_file());}}
    let q=|p:f64,min:usize| (timed&&total>=min).then(||sampled.value_at_quantile(p));
    println!("{}",serde_json::json!({"ops":total,"ops_s":1e9*total as f64/wall as f64,"admit_ops_s":1e9*total as f64/admit as f64,"cpu_ns_op":cs as f64/total as f64,"p95_ns":q(0.95,200),"p99_ns":q(0.99,1000),"p999_ns":q(0.999,100000),"retry":retries,"rss_kib":rss,"pss_kib":pss,"reopen_us":reopen,"verified":keys,"final_barrier_us":(wall-admit) as f64/1000.0}));
}
