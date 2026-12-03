//! Review-only standalone Cargo example. Copy unchanged into examples/ of either exact checkout.
#![allow(unexpected_cfgs)]
use nazo_state::{FixedClock,Store,WriteStore};
use std::{env,fs,hint::black_box,io,path::Path,time::Instant};

fn hwm() -> usize {
    fs::read_to_string("/proc/self/status").unwrap().lines().find(|l|l.starts_with("VmHWM:")).unwrap()
    .split_whitespace().nth(1).unwrap().parse().unwrap()
}
fn key(i: usize) -> Vec<u8> { (i as u64).wrapping_mul(0x9e3779b97f4a7c15).to_le_bytes().to_vec() }
fn value(i: usize,n:usize) -> Vec<u8> {(0..n).map(|j|(i*73+j*31) as u8).collect()}
fn main() -> io::Result<()> {
    let a:Vec<_>=env::args().collect();
    let mode=a[1].as_str();let path=Path::new(&a[2]);let n=8192;
    if mode=="seed" {
        let db=WriteStore::open_with_shards(path.join("short"),64)?;
        let g=WriteStore::open_with_shards(path.join("generic"),64)?;
        for i in 0..n { db.insert(key(i),value(i,23))?;g.insert(i as u64,i as u64*3)?; }
        db.sync()?;g.sync()?;return Ok(())
    }
    if mode=="memory" {
        let db=Store::with_shards(n,64);
        for i in 0..n {db.insert(i,i*3);}
        let t=Instant::now();let mut sum=0usize;
        for i in 0..1_000_000usize {
            let k=(i.wrapping_mul(0x9e3779b9)>>7)%n;
            if i%5==0 {black_box(db.insert(k,k*3));} else {sum+=db.read(&k,|v| *v.unwrap());}
        }
        let ns=t.elapsed().as_nanos();println!("{ns} {} {ns} {sum}",hwm());return Ok(())
    }
    let clock=FixedClock::new();let t=Instant::now();
    if mode=="generic" {
        let db=WriteStore::<u64,u64>::open_with_shards_and_clock(path,64,clock)?;
        let opened=t.elapsed().as_nanos();let peak=hwm();
        for i in 0..n as u64 {assert_eq!(db.read(&i,|v|v.copied())?,Some(i*3));}
        drop(db);println!("{opened} {peak} {} {n}",t.elapsed().as_nanos());return Ok(())
    }
    #[cfg(split_candidate)]
    let db=WriteStore::<Vec<u8>,Vec<u8>>::open_bytes_with_shards_and_clock(path,64,clock)?;
    #[cfg(not(split_candidate))]
    let db=WriteStore::<Vec<u8>,Vec<u8>>::open_with_shards_and_clock(path,64,clock)?;
    let opened=t.elapsed().as_nanos();let peak=hwm();
    let size=match mode {"large"=>4096,"short"=>23,_=>panic!()};
    assert_eq!(db.resident_len()?,n);
    let vals:Vec<_>=(0..256).map(|i|value(i,size)).collect();
    for i in 0..n {assert!(db.read(key(i).as_slice(),|v|v==Some(&vals[i%256]))?);}
    drop(db);println!("{opened} {peak} {} {n}",t.elapsed().as_nanos());Ok(())
}

