use nazo_state::ByteStore;
use std::time::{Duration,Instant};
fn phase(name:&str,mark:Instant,examined:usize,removed:usize) {
    let ns=mark.elapsed().as_nanos();
    let kb=|path:&str,field:&str|->usize {
        std::fs::read_to_string(path).unwrap().lines().find(|s|s.starts_with(field)).unwrap()
            .split_whitespace().nth(1).unwrap().parse().unwrap()
    };
    println!("{name},{ns},{examined},{removed},{},{}",kb("/proc/self/smaps_rollup","Pss:"),kb("/proc/self/status","VmHWM:"));
}
fn k(i:usize)->[u8;8]{(i as u64).to_le_bytes()}
fn main(){
    let args:Vec<_>=std::env::args().collect();
    let n:usize=args[1].parse().unwrap(); let shards:usize=args[2].parse().unwrap();
    let t=Instant::now(); let db=ByteStore::new(shards);
    if n==0{db.shrink_to_fit();phase("empty-shards",t,0,0);return;}
    let far=Instant::now()+Duration::from_secs(3600);
    for i in 0..n {db.set(&k(i),b"v");}
    phase("seed",t,0,0);
    let t=Instant::now();
    for i in 0..n/32 {assert!(db.expire(&k(i),Some(far)).unwrap());}
    phase("sparse-fill",t,0,0);
    let t=Instant::now();
    for j in 0..32 {for i in 0..n/32 {
        assert!(db.expire(&k((i*37)%(n/32)),Some(far+Duration::from_nanos(j))).unwrap());
    }}
    phase("sparse-renew",t,0,0);
    for (mode,pre) in [("sparse-burst",false),("dense-burst",true),("sparse-again",false)] {
        let t=Instant::now();
        if pre {for i in 0..n/2 {db.put(&k(i),b"v",Some(far)).unwrap();}phase("sparse-to-dense",t,0,0);}
        if mode=="sparse-again" {
            for i in 128..n/2 {assert!(db.expire(&k(i),None).unwrap());}
            for _ in 0..3 {db.sweep_budget(shards);}
            phase("dense-to-sparse",t,0,0);
        }
        let t=Instant::now(); let mut e=0;let mut d=0;
        for r in 0..128 {
            for j in 0..8 {let i=n/2 + ((r*43+j*129)%(n/2));
                db.put(&k(i),b"x",Some(t)).unwrap();}
            let s=db.sweep_budget(shards);assert_eq!(s.removed,8);
            e+=s.examined;d+=s.removed;
        }
        phase(mode,t,e,d);
    }
    let t=Instant::now();for i in 0..64{db.put(&k(n+i),b"x",Some(t)).unwrap();}
    for i in n+100..3*n {db.set(&k(i),b"grow");}
    let s=db.sweep_budget(shards);assert_eq!(s.removed,64);phase("grow-with-due",t,s.examined,s.removed);
    let t=Instant::now(); for i in n+100..3*n {assert!(db.delete(&k(i)).unwrap());}
    for i in 0..8 {db.put(&k(n+i),b"x",Some(t)).unwrap();}
    db.shrink_to_fit();
    let s=db.sweep_budget(shards);assert_eq!(s.removed,8);phase("shrink-with-due",t,s.examined,s.removed);
    for i in 0..128 {assert_eq!(db.expiration(&k(i)),Some(Some(far)));}
}
