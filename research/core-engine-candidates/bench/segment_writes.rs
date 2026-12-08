#![allow(dead_code)]
#[path="../src/disk.rs"]
mod disk;
use disk::{Change,Disk};
use std::{env, path::Path, time::Instant};
fn main() {
    let args:Vec<_>=env::args().collect();
    let path=Path::new(&args[1]);
    let sync=args[2]=="sync";
    let size:usize=args[3].parse().unwrap();
    let ops:usize=args[4].parse().unwrap();
    let mut store=Disk::open(path,sync,|_|Ok(())).unwrap();
    let mut v=vec![0xf9;size];
    let mut lat=Vec::with_capacity(ops);
    let begin=Instant::now();
    for i in 0..ops {
        v[..8].copy_from_slice(&(i as u64).to_le_bytes());
        let t=Instant::now();
        store.append(&[Change::Put(b"key",&v,0)]).unwrap();
        lat.push(t.elapsed().as_nanos());
    }
    let writes=begin.elapsed().as_nanos();
    store.sync().unwrap();
    let total=begin.elapsed().as_nanos();
    drop(store);
    let segs=std::fs::read_dir(path).unwrap()
        .filter(|e|e.as_ref().unwrap().file_name().to_string_lossy().starts_with("wal-")).count();
    let mut last=usize::MAX;
    let reopen=Instant::now();
    let _reopened=Disk::open(path,sync,|change|{
        if let Change::Put(k,v,0)=change {
            assert_eq!(k,b"key");assert_eq!(v.len(),size);
            last=u64::from_le_bytes(v[..8].try_into().unwrap()) as usize;
        }Ok(())
    }).unwrap();
    assert_eq!(last,ops-1);
    let recover=reopen.elapsed().as_nanos();
    lat.sort_unstable();
    println!("{size},{ops},{segs},{writes},{total},{},{},{recover}",
        lat[(ops*99).div_ceil(100)-1],lat[ops-1]);
}
