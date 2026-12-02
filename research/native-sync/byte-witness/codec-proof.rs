use nazo_state::{Change,DurableStore};
use std::{io,path::Path};

mod e_bytes {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::{DeserializeOwned, Visitor}};
    include!("../../e-bulk.rs");
}
use e_bytes::{Bulk,Value};

const LENS:[usize;8]=[0,1,64,127,128,4096,8192,16384];

fn payload(len:usize,key:u64)->Vec<u8>{
    (0..len).map(|i|(i as u8).wrapping_mul(131).wrapping_add(key as u8)).collect()
}

fn expected<V:Value>(db:&DurableStore<u64,V>,suffix:bool)->io::Result<()>{
    for (index,len) in LENS.into_iter().enumerate() {
        let key=index as u64+10;
        db.read(&key, |v| assert_eq!(v.unwrap().bytes(),payload(len,key)))?;
    }
    for (key,content) in [(3,&[13u8,0,1][..]),(4,&[][..]),(999,&[255u8,1,0][..])] {
        db.read(&key,|value| {
            if key!=999 || suffix {assert_eq!(value.unwrap().bytes(),content)}
            else {assert!(value.is_none())}
        })?;
    }
    db.read(&5,|v|assert!(v.is_none()))?;
    db.read(&55,|v|assert_eq!(v.unwrap().bytes(),payload(64,55)))?;
    Ok(())
}

fn run<V:Value>(op:&str,policy:&str,path:&Path)->io::Result<()>{
    let db=if policy=="vec-layout" {
        DurableStore::<u64,V>::open_with_shards(path,256)?
    } else {
        assert_eq!(policy,"v2-layout");
        DurableStore::<u64,V>::open_partitioned_with_shards(path,256)?
    };
    match op {
        "seed"=>{
            db.insert(5,V::owned(b"will be removed"))?;
            db.insert(4,V::owned(&payload(4096,4)))?;
            db.checkpoint()?;
        },
        "append"=>{
            db.read(&5,|v|assert_eq!(v.unwrap().bytes(),b"will be removed"))?;
            for (index,len) in LENS.into_iter().enumerate() {
                let key=index as u64+10;
                db.insert(key,V::owned(&payload(len,key)))?;
            }
            db.transaction([3,4,5],|x| {
                assert!(x[0].is_none() && x[1].is_some() && x[2].is_some());
                ([Change::set(V::owned(&[13,0,1])),Change::set(V::owned(&[])),Change::Delete],())
            })?;
            std::thread::scope(|scope| scope.spawn(|| db.transaction([55,3],|x| {
                assert!(x[0].is_none());
                assert_eq!(x[1].as_ref().unwrap().value.bytes(),[13,0,1]);
                ([Change::set(V::owned(&payload(64,55))),Change::Keep],())
            })).join().unwrap())?;
            expected(&db,false)?;
        },
        "cross-checkpoint"=>{
            expected(&db,false)?;
            db.checkpoint()?;
            db.insert(999,V::owned(&[255,1,0]))?;
        },
        "read"=>expected(&db,true)?,
        _=>panic!("unknown probe operation"),
    }
    println!("verified {policy}:{op}");
    Ok(())
}

fn main()->io::Result<()>{
    let args:Vec<_>=std::env::args().skip(1).collect();
    let (op,c,policy,path)=(args[0].as_str(),args[1].as_str(),args[2].as_str(),Path::new(&args[3]));
    match c {
        "vec"=>run::<Vec<u8>>(op,policy,path),
        "bulk"=>run::<Bulk>(op,policy,path),
        _=>panic!("unknown probe codec"),
    }
}

