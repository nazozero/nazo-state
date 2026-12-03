#[path="disk.rs"] mod disk;
use std::{path::Path, fs};
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let wal: bool = a[1].parse().unwrap();
    let stable: bool = a[2].parse().unwrap();
    let mut d = disk::Disk::open(Path::new(&a[3]),0,1,wal,|_,_,_|{}).unwrap();
    if wal {d.append(1,b"k",Some(b"v")).unwrap();}
    fs::write(&a[4],b"").unwrap();
    d.checkpoint(1,stable,|emit|emit(b"k",b"v")).unwrap();
    fs::remove_file(&a[4]).unwrap();
}
