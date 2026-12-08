#[path="stock_common.rs"]
#[allow(dead_code)]
mod common;
use common::{cpu,cycles,key,seed,value,verify};
use nazo_state::PersistentStore;
use std::{io::{self,Write},path::Path,time::{Duration,Instant}};
type Db=PersistentStore<false>;
fn main()->io::Result<()>{
    let a:Vec<_>=std::env::args().skip(1).collect();
    let p=Path::new(&a[1]);let n=a[2].parse().unwrap();let z=a[3].parse().unwrap();
    let simple=a[4]=="simple";
    if a[0]=="seed"{
        if simple{
            let db=Db::open_with_shards(p,4)?;
            for i in 0..n{db.put(&key(i),&value(i,z),(i%3==0).then_some(Instant::now()+Duration::from_secs(86400)))?;}
            db.durability_barrier()?;
        }else{seed(p,n,z)?;}
        return Ok(())
    }
    let memory=a[0]=="memory";
    if memory{
        println!("BEFORE");io::stdout().flush()?;io::stdin().read_line(&mut String::new())?;
    }
    for iteration in 0..if memory{1}else{4}{
        let c=cpu();let k=cycles();let t=Instant::now();
        let db=Db::open_with_shards(p,4)?;
        let wall=t.elapsed().as_nanos();let ticks=cycles()-k;let used=cpu()-c;
        if simple{
            for i in 0..n{
                db.read(&key(i),|v|assert_eq!(v,Some(value(i,z).as_slice())))?;
                if i%3==0 {assert!(db.ttl(&key(i))?.unwrap().unwrap()>Duration::from_secs(23*3600));}
                else{assert_eq!(db.ttl(&key(i))?,Some(None));}
            }
            db.read(b"missing",|v|assert!(v.is_none()))?;
        }else{verify(&db,n,z)?;}
        println!("TIME {iteration} {wall} {used} {ticks}");
    }
    Ok(())
}
