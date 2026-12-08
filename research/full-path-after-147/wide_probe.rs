use nazo_state::ByteStore;
use std::{env, hint::black_box, time::Instant};

fn key(i: usize) -> [u8; 16] {
    let mut k = [0; 16];
    k[..8].copy_from_slice(&(i as u64).to_le_bytes());
    k[8..].copy_from_slice(&(i as u64).wrapping_mul(0x9e3779b97f4a7c15).to_be_bytes());
    k
}
fn main() {
    let a: Vec<_> = env::args().skip(1).map(|a| a.parse::<usize>().unwrap()).collect();
    let [n, width, shape] = a[..] else { panic!("rows width key-width (0=mixed)") };
    assert!((16..=106).contains(&width));
    let db = ByteStore::new(256);
    let key_width = |i: usize| if shape == 0 { 8 + i % 9 } else { shape };
    let value = |i: usize| { let mut p=[0;106]; p[..8].copy_from_slice(&(i as u64).to_le_bytes()); p[width-1]=i as u8; p };
    let t = Instant::now();
    for i in 0..n { db.set(&key(i)[..key_width(i)], &value(i)[..width]); }
    let put = t.elapsed().as_nanos();
    let pss: usize = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap().lines()
        .find(|l| l.starts_with("Pss:")).unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
    let mut x=1u64;
    let mut samples=Vec::new();
    let t=Instant::now();
    for j in 0..1<<20 {
        x=x.wrapping_mul(6364136223846793005).wrapping_add(1);
        let i=(x>>32) as usize%n;
        let k=key(i);
        let s=(j%32==0).then(Instant::now);
        db.read(black_box(&k[..key_width(i)]), |v| {
            let v=v.unwrap(); assert_eq!(v.len(),width);
            assert_eq!(u64::from_le_bytes(v[..8].try_into().unwrap()),i as u64);
            assert_eq!(v[width-1], i as u8);
        });
        if let Some(s)=s { samples.push(s.elapsed().as_nanos()); }
    }
    let read=t.elapsed().as_nanos();
    samples.sort_unstable();
    let t=Instant::now();
    for i in 0..n { assert_eq!(db.take(&key(i)[..key_width(i)]).unwrap(), &value(i)[..width]); }
    println!("{put},{pss},{read},{},{}", samples[(samples.len()*99).div_ceil(100)-1], t.elapsed().as_nanos());
}
