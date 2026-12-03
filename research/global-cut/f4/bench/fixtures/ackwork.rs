include!(env!("NAZO_BENCH_ADAPTER"));
use std::path::Path;
fn data(id:usize,n:usize) -> Vec<u8> {
    let mut v=vec![id as u8;n];v[..8].copy_from_slice(&(id as u64).to_le_bytes());v
}
fn main() {
    let a=std::env::args().collect::<Vec<_>>();let db=Backend::open(Path::new(&a[2]),8);
    let n=a[3].parse().unwrap();
    if a[1]=="verify" {
        for id in 0usize..256 {db.expect(id.to_le_bytes().into(),&data(id,n));}
        db.close();println!("256");return;
    }
    std::thread::scope(|s| {
        for w in 0..4 {
            let db=&db;
            s.spawn(move || {for id in (w..256usize).step_by(4) {db.put(id.to_le_bytes().to_vec(),data(id,n));}});
        }
    });
    if a[1]=="fence" {db.save();}
    use std::io::Write;
    println!("RETURNED");std::io::stdout().flush().unwrap();
    loop {std::thread::park();}
}
