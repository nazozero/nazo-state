use nazo_split_eof::DurableStore;
use serde_json::{Value, json};
use std::fs::{File, read_to_string};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::os::unix::fs::FileExt;
use std::os::unix::fs::MetadataExt;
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

fn stat(path:&Path) -> Value {
    let live=File::open(path.join("state.wal")).unwrap();
    let f=live.metadata().unwrap();
    let spare=std::fs::metadata(path.join("state.spare")).ok();
    let mut h=[0;24];
    let read=live.read_at(&mut h,0).unwrap();
    let pool = read==24 && &h[..8]==b"NZSPLT01";
    let edge=if pool {4096+u64::from_le_bytes(h[8..16].try_into().unwrap())} else {8};
    let generation=if pool {u64::from_le_bytes(h[16..24].try_into().unwrap())} else {0};
    json!({"wal_bytes":f.len(),"tail_bytes":f.len()-edge,"allocated_bytes":f.blocks()*512,
        "total_bytes":(f.blocks()+spare.as_ref().map_or(0,|x|x.blocks()))*512,
        "inode":f.ino(),"spare":spare.as_ref().map(|s|s.ino()),"generation":generation})
}

fn wal_records(path:&Path) -> (usize,usize) {
    let file=File::open(path.join("state.wal")).unwrap();
    let mut r=BufReader::new(&file);
    let mut head=[0;8];
    r.read_exact(&mut head).unwrap();
    let split=&head==b"NZSPLT01";
    let boundary=if split {
        let mut capacity=[0;8];r.read_exact(&mut capacity).unwrap();4096+u64::from_le_bytes(capacity)
    }else{
        assert_eq!(&head,b"NZSTATE1");8
    };
    r.seek(SeekFrom::Start(boundary)).unwrap();
    let mut record=[0;20];
    let mut payload=Vec::new();
    let mut n=0;
    let mut external_n=0;
    let mut offset=4096;
    while r.read(&mut record[..1]).unwrap()==1 {
        r.read_exact(&mut record[1..]).unwrap();
        let frame=u64::from_le_bytes(record[..8].try_into().unwrap());
        assert_eq!(frame,!u64::from_le_bytes(record[8..16].try_into().unwrap()));
        let external=split && frame >> 63 != 0;
        let len=if external {frame & !(1<<63)} else {frame};
        payload.resize(len as usize,0);
        if external {
            assert!(offset+len<=boundary);
            file.read_exact_at(&mut payload,offset).unwrap();
            offset+=len;
            external_n+=1;
        }else{r.read_exact(&mut payload).unwrap();}
        assert_eq!(crc32fast::hash(&payload),u32::from_le_bytes(record[16..].try_into().unwrap()));
        n+=1;
    }
    (n,external_n)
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

fn window(db: &Db,w:Work<'_>,versions:&mut [u64;256]) -> Value {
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
                for (key,write,version) in list {
                    if write {
                        let old=db.insert(key as u64,bytes(key,version,w.size)).unwrap();
                        assert!(old.is_some());
                    } else {
                        assert!(db.read(&(key as u64),|v|v.is_some_and(|x|
                            x.len()==w.size && x[..8]==(key as u64).to_le_bytes() &&
                            x[8..16]==version.to_le_bytes())).unwrap());
                    }
                }
                sender.send(()).unwrap();
            });
        }
        drop(send);
        let t=Instant::now();let c=cpu_clock();
        go.wait();
        for _ in 0..worker_count {
            loop {
                match recv.recv_timeout(Duration::from_millis(50)) {
                    Ok(())=>break,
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

fn main() {
    let a:Vec<_>=std::env::args().collect();
    let root=Path::new(&a[2]);
    if a[1] == "open" {
        match Db::open(root) {
            Ok(d) => {
                let a=d.read(&0,|x|x.map(|v|v[16])).unwrap();
                let b=d.read(&1,|x|x.map(|v|v[16])).unwrap();
                println!("{a:?} {b:?}");
            }
            Err(e) => println!("{:?}: {}",e.kind(),e),
        }
        return;
    }
    if a[1] == "atomic-seed" || a[1] == "atomic-update" {
        let d=Db::open(root).unwrap();
        let v=if a[1] == "atomic-seed" {1} else {2};
        d.transaction([0,1],|_|([nazo_split_eof::Change::set(vec![v;64]),nazo_split_eof::Change::set(vec![v;64])],())).unwrap();
        println!("ack {v}");
        return;
    }
    let n:usize=a[3].parse().unwrap();
    let size:usize=a[4].parse().unwrap();
    let pct:u64=a[5].parse().unwrap();
    let seed:u64=a[6].parse().unwrap();
    let cpus:Vec<_>=a[7].split(',').map(|i|i.parse().unwrap()).collect();
    pin(a[8].parse().unwrap());
    let (db,open_ns,open_cpu)=time_io(||Db::open(root).unwrap());
    let cold_memory=memory();
    let ((),seed_ns,seed_cpu)=time_io(||{for k in 0..256 {db.insert(k as u64,bytes(k,0,size)).unwrap();}});
    let mut oracle=[0;256];
    let created=stat(root);
    let mut windows=Vec::new();
    let mut rotations=Vec::new();
    for i in 0..3 {
        let w=window(&db,Work{cores:&cpus,size,n,pct_write:pct,seed:seed ^ ((i as u64)*0x12345678)},&mut oracle);
        audit(&db,&oracle,size);
        let before=stat(root);
        windows.push(w);
        if i==2 { break; }
        let ((),wall,cpu)=time_io(||db.checkpoint().unwrap());
        let after=stat(root);
        rotations.push(json!({"wall_ns":wall,"cpu_ns":cpu,"before":before,"after":after,"memory_kib":memory()}));
    }
    let before_reopen=stat(root);
    let (frames,external)=wal_records(root);
    assert_eq!(frames,windows.last().unwrap()["writes"].as_u64().unwrap() as usize+1);
    drop(db);
    let (db,reopen_ns,reopen_cpu)=time_io(||Db::open(root).unwrap());
    let reopen_memory=memory();
    audit(&db,&oracle,size);
    println!("{}",json!({"create_ns":open_ns,"create_cpu_ns":open_cpu,"create_memory_kib":cold_memory,
        "seed_ns":seed_ns,"seed_cpu_ns":seed_cpu,"after_seed":created,"windows":windows,"rotations":rotations,
        "before_reopen":before_reopen,"after_reopen":stat(root),"reopen_ns":reopen_ns,"reopen_cpu_ns":reopen_cpu,
        "reopen_memory_kib":reopen_memory,"frames":frames,"external_frames":external,
        "oracle":digest(&oracle),"verified":256,"errors":0}));
}
