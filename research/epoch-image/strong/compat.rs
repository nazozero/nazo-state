use nazo_state::{Change, FixedClock, PersistentStore};
use std::env;

fn run<const SYNC: bool>(args: &[String]) -> std::io::Result<()> {
    type Db<const S: bool> = PersistentStore<Vec<u8>, Vec<u8>, S>;
    let db = if args[2] == "bytes" {
        Db::<SYNC>::open_bytes_with_shards_and_clock(&args[3], 8, FixedClock::new())?
    } else {
        Db::<SYNC>::open_with_shards(&args[3], 8)?
    };
    let k = |i| vec![i];
    match args[4].as_str() {
        "prefix" => {
            db.insert(k(7), vec![231; 16385])?;
            db.checkpoint()?;
        }
        "suffix" => {
            assert_eq!(db.read(&k(7), |v| v.cloned())?, Some(vec![231; 16385]));
            db.replace_many_owned(vec![(k(1), vec![1; 128]), (k(2), vec![2; 4096])])?;
            db.transaction([k(1), k(3)], |old| {
                assert_eq!(old[0].unwrap().value.len(), 128);
                assert!(old[1].is_none());
                ([Change::Delete, Change::set(vec![3; 256])], ())
            }).unwrap();
            assert_eq!(db.remove_many_owned(vec![k(7), k(8)])?, 1);
            db.durability_barrier()?;
        }
        "verify" => {
            assert_eq!(db.resident_len()?, 2);
            assert_eq!(db.read(&k(1), |v| v.cloned())?, None);
            assert_eq!(db.read(&k(7), |v| v.cloned())?, None);
            assert_eq!(db.read(&k(2), |v| v.cloned())?, Some(vec![2; 4096]));
            assert_eq!(db.read(&k(3), |v| v.cloned())?, Some(vec![3; 256]));
        }
        _ => panic!("unknown action"),
    }
    Ok(())
}
fn main() -> std::io::Result<()> {
    let args: Vec<_> = env::args().collect();
    match args[1].as_str() {
        "sync" => run::<true>(&args),
        "write" => run::<false>(&args),
        _ => panic!("unknown mode"),
    }
}
