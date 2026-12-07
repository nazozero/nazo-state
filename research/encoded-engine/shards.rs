// Black-box consumer of the same public API on both commits.
use nazo_state::sharded_bytes::{MemoryShard, ShardState};
use std::{fs, hint::black_box, sync::Arc, time::Instant};

fn pss() -> u64 {
    fs::read_to_string("/proc/self/smaps_rollup").unwrap()
        .lines().find(|s|s.starts_with("Pss:")).unwrap()
        .split_whitespace().nth(1).unwrap().parse().unwrap()
}

fn key(n:usize,len:usize)->Vec<u8>{
    let mut k=vec![0xa5;len];k[..8].copy_from_slice(&n.to_le_bytes());k
}

fn main(){
    let args=std::env::args().skip(1).map(|s|s.parse::<usize>().unwrap()).collect::<Vec<_>>();
    let (n,klen,vlen)=(args[0],args[1],args[2]);
    let mut shard=MemoryShard::default(); let empty=pss();
    let start=Instant::now();
    for i in 0..n {
        let k=Arc::from(key(i,klen)); let v=Arc::new(vec![i as u8;vlen]);
        shard.apply(k,Some(v));
    }
    let put=start.elapsed().as_nanos(); let rss=pss().saturating_sub(empty);
    let mut observed=0; let start=Instant::now();
    shard.begin_snapshot();
    let mut out=Vec::new(); let mut same=0;
    loop{
        let done=shard.snapshot_chunk(64,&mut out);
        for (k,v) in out.drain(..){
            let physical=shard.get(&k).unwrap();
            assert_eq!(physical.len(),vlen);
            assert_eq!(v[0],k[0]);
            assert_eq!(v.as_slice(),physical);
            same+=usize::from(physical.as_ptr()==v.as_ptr());
            black_box(physical[physical.len()-1]);
            observed+=1;
        }
        if done{break;}
    }
    assert_eq!(observed,n); assert_eq!(same,n);drop(shard.end_snapshot());
    println!("{n},{klen},{vlen},{rss},{put},{},{}", start.elapsed().as_nanos(),same);
}
