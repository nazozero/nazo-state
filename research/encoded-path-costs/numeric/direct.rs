use nazo_state::{ByteStore, Change};
use std::{env, hint::black_box, time::Instant};
#[repr(C)]
struct Timespec { sec: i64, nsec: i64 }
unsafe extern "C" { fn clock_gettime(id: i32, out: *mut Timespec) -> i32; }
fn cpu_ns() -> u64 {
    let mut t=Timespec { sec:0,nsec:0 };
    assert_eq!(unsafe {clock_gettime(3,&mut t)},0);
    t.sec as u64 * 1_000_000_000+t.nsec as u64
}
fn main() {
    let args: Vec<_>=env::args().collect();
    let mode=&args[1];
    let width:usize=args[2].parse().unwrap();
    let n:u64=args[3].parse().unwrap();
    assert!(n.is_multiple_of(64));
    let keys: Vec<_>=(0..64).map(|i|{let mut k=vec![0u8;width];k[0]=i;k}).collect();
    let db = ByteStore::new(256);
    for k in &keys {if mode == "decimal" { db.set(k, b"0"); } else { db.set(k, &0u64.to_le_bytes()); }}
    let cpu=cpu_ns();
    let wall=Instant::now();
    for i in 0..n {
        let k=&keys[(i % 64) as usize];
        let pass=i/64;
        let expected=pass.to_le_bytes();
        let mut next=[0u8;9];
        next[..8].copy_from_slice(&(pass+1).to_le_bytes());
        let len=if mode=="vary" {(8+pass%2) as usize} else {8};
        if mode == "decimal" {
            let observed = db.update(k, |old| {
                let e = old.unwrap();
                let n = std::str::from_utf8(e.value).unwrap().parse::<i64>().unwrap().checked_add(1).unwrap();
                (Change::Put { value: n.to_string().into_bytes(), expires_at: e.expires_at }, n)
            }).unwrap();
            assert_eq!(observed as u64, pass+1);
        } else if mode=="borrowed" {
            db.update_borrowed(k,|old|{
                let old=old.unwrap();
                assert_eq!(old.value[..8],expected);
                (Change::Put{value:&next[..len],expires_at:old.expires_at},())
            }).unwrap();
        } else if mode=="keep" {
            db.update_borrowed(k,|old|{
                assert_eq!(black_box(old.unwrap().value),&[0u8;8]);
                (Change::Keep,())
            }).unwrap();
        } else {
            db.update(k,|old|{
                let old=old.unwrap();
                assert_eq!(old.value[..8],expected);
                (Change::Put{value:next[..len].to_vec(),expires_at:old.expires_at},())
            }).unwrap();
        }
    }
    let elapsed=wall.elapsed().as_nanos();
    let cpu=cpu_ns()-cpu;
    for k in &keys {
        if mode=="decimal" {
            db.read(k, |v| assert_eq!(v.unwrap(), (n/64).to_string().as_bytes()));
        } else {
            db.read(k,|v|assert_eq!(v.unwrap()[..8],(if mode=="keep"{0}else{n/64}).to_le_bytes()));
        }
    }
    println!("{elapsed},{cpu}");
}
