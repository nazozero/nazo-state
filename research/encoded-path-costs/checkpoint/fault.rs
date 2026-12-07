use nazo_state::PersistentStore;
use std::{env, io, process};
fn exercise<const SYNC: bool>(op: &str, path: &str) -> io::Result<()> {
    let db = PersistentStore::<SYNC>::open_with_shards(path,4)?;
    match op {
        "seed" => {
            db.replace_many_owned((0u8..16).map(|k|(vec![k],vec![k;16384])).collect())?;
            db.durability_barrier()?;
        },
        "cut" => {
            if let Err(err)=db.checkpoint() {
                assert_eq!(err.raw_os_error(),Some(5));
                assert!(db.put(b"forbidden",b"data",None).is_err());
                process::exit(77);
            }
        },
        "verify" => {
            for k in 0u8..16 {
                db.read(&[k],|v|assert_eq!(v.unwrap(), vec![k;16384]))?;
            }
            db.read(b"forbidden",|v|assert!(v.is_none()))?;
            db.put(b"post",b"works",None)?;
            db.durability_barrier()?;
            drop(db);
            let reopened=PersistentStore::<SYNC>::open_with_shards(path,4)?;
            reopened.read(b"post",|v|assert_eq!(v,Some(&b"works"[..])))?;
        },
        _=>panic!("unknown operation"),
    }
    Ok(())
}
fn main()->io::Result<()> {
    let a:Vec<_>=env::args().collect();
    if a[2]=="sync"{exercise::<true>(&a[1],&a[3])} else{exercise::<false>(&a[1],&a[3])}
}
