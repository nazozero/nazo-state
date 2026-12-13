//! Compare the same completed state transitions and count cross-shard reporting skew.
//! A worker adds the successor before taking and consuming its predecessor.
use nazo_state::{ByteStore,MemoryIntrospection};
use std::{hint::black_box, io::{self,Write},sync::{Barrier,atomic::{AtomicBool,Ordering}},thread,time::{Duration,Instant}};

fn key(i:usize,j:usize)->[u8;8] { ((i*65536+j%256) as u64).to_le_bytes() }
const V:[u8;32]=[4;32];
const GROUP:usize=16;
fn latency(v:&mut [u64])->[u64;4] {
    v.sort_unstable();
    let p=|m:usize|if v.is_empty(){0}else{v[(v.len()*m).div_ceil(1000)-1]};
    [p(500usize),p(950),p(990),p(999)]
}
fn ack(text:&str) {
    io::stdout().flush().unwrap();
    let mut buf=String::new();
    io::stdin().read_line(&mut buf).unwrap();
    assert_eq!(buf.trim(),text);
}
fn main(){
    let args:Vec<usize>=std::env::args().skip(1).map(|s|s.parse().unwrap()).collect();
    let [w,q,us,ops]=args[..] else{panic!()};
    assert!(w>0 && ops.is_multiple_of(256));
    let mut lat=Vec::with_capacity(w*ops/GROUP);
    let finish=AtomicBool::new(false);
    let db=ByteStore::new(256);
    for i in 0..w {db.set(&key(i,0),&V);}
    let observed=||black_box(black_box(&db).memory_usage());
    let check=||{
        let v=observed();
        assert_eq!((v.keys,v.payload_bytes),(w,40*w));
        assert!(v.peak_bytes>=v.allocated_bytes);
        assert_eq!(v.allocated_bytes,db.memory_allocated().unwrap());
    };
    check();
    let ready=Barrier::new(w+q+1);
    let start=Barrier::new(w+q+1);
    let done=Barrier::new(w+1);
    let hold=Barrier::new(w+q+1);
    thread::scope(|s|{
        let mut workers=vec![];
        let mut counters=vec![];
        for _ in 0..q{
            counters.push(s.spawn(||{
                let (mut samples,mut bad_keys,mut bad_bytes,mut disagree)=(0u64,0u64,0u64,0u64);
                let (mut lo,mut hi)=(usize::MAX,0usize);
                let mut latency=Vec::with_capacity(8192);

                ready.wait(); start.wait();
                while !finish.load(Ordering::Acquire) {
                    let sample=us!=0 || samples.is_multiple_of(256);
                    let t=sample.then(Instant::now);
                    let v=observed();
                    if let Some(t)=t && latency.len()<latency.capacity(){latency.push(t.elapsed().as_nanos() as u64);}
                    samples+=1;

                    lo=lo.min(v.keys);hi=hi.max(v.keys);
                    bad_keys+=u64::from(!(w..=2*w).contains(&v.keys));
                    bad_bytes+=u64::from(!(w*40..=w*80).contains(&v.payload_bytes)||v.payload_bytes%40!=0);
                    disagree+=u64::from(v.keys*40!=v.payload_bytes);
                    if us!=0 {thread::sleep(Duration::from_micros(us as u64));}
                }
                hold.wait();
                (samples,bad_keys,bad_bytes,disagree,lo,hi,latency)
            }));
        }
        for i in 0..w{
            let (db,ready,start,done,hold)=(&db,&ready,&start,&done,&hold);
            workers.push(s.spawn(move ||{
                let mut latency=vec![u64::MAX;ops/GROUP];
                ready.wait();start.wait();
                for (block,out) in latency.iter_mut().enumerate(){
                    let t=Instant::now();
                    for j in block*GROUP..(block+1)*GROUP {
                        db.set(&key(i,j+1),&V);
                        assert_eq!(db.take(&key(i,j)).unwrap(),V);
                    }
                    *out=t.elapsed().as_nanos() as u64;
                }
                done.wait();
                hold.wait();
                latency
            }));
        }
        ready.wait();
        println!("ready");ack("go");
        let now=Instant::now();start.wait();done.wait();
        let ns=now.elapsed().as_nanos();
        finish.store(true,Ordering::Release);
        let t=Instant::now();
        let first=observed();
        let settled=t.elapsed().as_nanos();
        assert_eq!((first.keys,first.payload_bytes),(w,40*w));
        println!("{ns}");ack("verify");
        hold.wait();
        for h in workers{lat.extend(h.join().unwrap());}
        let (mut samples,mut bad_keys,mut bad_bytes,mut mismatch)=(0,0,0,0);
        let (mut lo,mut hi)=(usize::MAX,0);
        let mut cold=Vec::new();
        for h in counters {
            let (a,b,c,d,l,u,x)=h.join().unwrap();
            samples+=a;bad_keys+=b;bad_bytes+=c;mismatch+=d;
            lo=lo.min(l);hi=hi.max(u);
            cold.extend(x);
        }
        if samples==0{lo=0;}
        check();
        for i in 0..w{assert_eq!(db.take(&key(i,0)).unwrap(), V);}
        let cleared=db.memory_usage();
        assert_eq!((cleared.keys,cleared.payload_bytes),(0,0));
        println!("{{\"samples\":{samples},\"bad_keys\":{bad_keys},\"bad_bytes\":{bad_bytes},\"mismatch\":{mismatch},\"min_keys\":{lo},\"max_keys\":{hi},\"settled_ns\":{settled},\"first_keys\":{},\"first_bytes\":{},\"report_samples\":{},\"report_latency\":{:?},\"latency\":{:?}}}", first.keys,first.payload_bytes,cold.len(),latency(&mut cold),latency(&mut lat));
    });
}
