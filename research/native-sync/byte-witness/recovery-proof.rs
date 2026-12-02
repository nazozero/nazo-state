use nazo_state::DurableStore;
use serde_json::json;
use std::{io,path::Path,thread,time::Instant};

mod e_bytes {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::{DeserializeOwned, Visitor}};
    include!("../../e-bulk.rs");
}
use e_bytes::{Bulk,Value};

fn cpu()->u64 {
    let mut t=libc::timespec{tv_sec:0,tv_nsec:0};
    assert_eq!(unsafe{libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut t)},0);
    t.tv_sec as u64*1_000_000_000+t.tv_nsec as u64
}

fn open<V:Value>(path:&Path)->io::Result<DurableStore<u64,V>>{
    DurableStore::<u64,V>::open_partitioned_with_shards(path,256)
}

fn seed(path:&Path)->io::Result<()>{
    let db=open::<Vec<u8>>(path)?;
    thread::scope(|s|{
        let handles:Vec<_>=(0..4).map(|lane|{
            let d=&db;
            s.spawn(move||->io::Result<()>{
                for seq in 0..256u64 {
                    let key=(seq%32)*4+lane;
                    d.insert(key,vec![seq as u8;4096])?;
                }
                Ok(())
            })
        }).collect();
        for t in handles {t.join().unwrap()?;}
        Ok::<_,io::Error>(())
    })?;
    Ok(())
}

fn verify<V:Value>(path:&Path)->io::Result<()>{
    let clock=Instant::now();
    let cpu0=cpu();
    let db=open::<V>(path)?;
    let open_cpu_ns=cpu()-cpu0;
    let open_wall_ns=clock.elapsed().as_nanos() as u64;
    for k in 0..128u64 {
        db.read(&k,|v|{
            let b=v.unwrap().bytes();
            assert_eq!(b.len(),4096);
            assert!(b.iter().all(|&c|c==(224+k/4) as u8));
        })?;
    }
    println!("{}",json!({"open_cpu_ns":open_cpu_ns,"open_wall_ns":open_wall_ns,"verified_keys":128}));
    Ok(())
}
fn main()->io::Result<()>{
    let args:Vec<_>=std::env::args().skip(1).collect();
    let dir=Path::new(&args[1]);
    match args[0].as_str() {
        "seed"=>seed(dir),
        "vec"=>verify::<Vec<u8>>(dir),
        "bulk"=>verify::<Bulk>(dir),
        _=>panic!("unknown mode"),
    }
}

