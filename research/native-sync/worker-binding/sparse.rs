use nazo_state::DurableStore;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier, mpsc};
use std::{fs, thread};
use std::time::Instant;

type Db = DurableStore<u64, Vec<u8>>;
const KEYS: u64 = 512;
const OPS: u64 = 2048;

fn cpu() -> u64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    assert_eq!(unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) },0);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

fn sizes(path:&Path) -> [u64;4] {
    std::array::from_fn(|i| fs::metadata(path.join(format!("lane-{i}/state.wal"))).unwrap().len())
}

fn pin(core: usize) {
    let mut set:libc::cpu_set_t=unsafe { std::mem::zeroed() };
    unsafe {
        libc::CPU_SET(core,&mut set);
        assert_eq!(libc::sched_setaffinity(0,std::mem::size_of_val(&set),&set),0);
    }
}

fn main() {
    let mut args=std::env::args_os().skip(1);
    let path=PathBuf::from(args.next().unwrap());
    let mode=args.next().unwrap();
    let right=if mode=="same" { 4 } else { assert_eq!(mode,"different"); 1 };
    let seed=args.next().unwrap().into_string().unwrap().parse::<u64>().unwrap();
    let db=Db::open_partitioned_with_shards(&path,256).unwrap();
    for k in 0..KEYS { db.insert(k,vec![0;4096]).unwrap(); }
    let (wall,cpu_ns,kinds,expected)=thread::scope(|scope| {
        let (primed,primed_rx)=mpsc::channel();
        let (done,done_rx)=mpsc::channel();
        let ready=Arc::new(Barrier::new(3));
        let release=Arc::new(Barrier::new(9));
        let mut init=Vec::new();
        for i in 0..8 {
            let (tx,rx)=mpsc::channel();
            init.push(tx);
            let (db,ready,release)=(&db,Arc::clone(&ready),Arc::clone(&release));
            let (primed,done)=(primed.clone(),done.clone());
            scope.spawn(move || {
                rx.recv().unwrap();
                db.insert(KEYS+i as u64,vec![0;4096]).unwrap();
                primed.send(i).unwrap();
                let owner=if i==0 { Some(0u64) } else if i==right { Some(1) } else {None};
                if let Some(owner)=owner {
                    pin([182,184][owner as usize]);
                    let mut state=seed ^ owner;
                    let mut versions=vec![0u8; (KEYS/2) as usize];
                    ready.wait();
                    for n in 0..OPS {
                        state=state.wrapping_mul(6364136223846793005).wrapping_add(1);
                        let k=(state>>32)%(KEYS/2);
                        let val=(n+1) as u8;
                        db.insert(k*2+owner,vec![val;4096]).unwrap();
                        versions[k as usize]=val;
                    }
                    done.send((owner,versions)).unwrap();
                }
                release.wait();
            });
        }
        let mut bound=Vec::new();
        for (i,tx) in init.iter().enumerate() {
            let old=sizes(&path);
            tx.send(()).unwrap();
            assert_eq!(primed_rx.recv().unwrap(),i);
            let new=sizes(&path);
            let lanes:Vec<_>=(0..4).filter(|&i|new[i]>old[i]).collect();
            assert_eq!(lanes.len(),1);
            bound.push(lanes[0]);
        }
        assert_eq!(bound[0]==bound[right],mode=="same");
        let old=sizes(&path);
        let before=Instant::now();
        let c0=cpu();
        ready.wait();
        let a=done_rx.recv().unwrap();
        let b=done_rx.recv().unwrap();
        let c=cpu()-c0;
        let w=before.elapsed().as_nanos() as u64;
        let new=sizes(&path);
        let kinds:Vec<_>=(0..4).filter(|&lane|new[lane]>old[lane]).collect();
        assert_eq!(kinds.len(),if mode=="same"{1}else{2});
        release.wait();
        (w,c,kinds,[a,b])
    });
    drop(db);
    let db=Db::open_partitioned_with_shards(&path,256).unwrap();
    for (owner,versions) in expected {
        for (i,version) in versions.into_iter().enumerate() {
            let k=i as u64*2+owner;
            assert!(db.read(&k,|value| value.is_some_and(|v| v.len()==4096 && v.iter().all(|&x|x==version))).unwrap());
        }
    }
    drop(db);
    fs::remove_dir_all(&path).unwrap();
    println!("{}",json!({"ops":OPS*2,"wall_ns":wall,"cpu_ns":cpu_ns,"ops_s":OPS as f64*2e9/wall as f64,
        "cpu_ns_op":cpu_ns as f64/(OPS*2) as f64,"verified_keys":KEYS,"active_wals":kinds,"seed":seed}));
}

