use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// A single owner for an OS resource. Dropping File releases the advisory lock.
// The path is the complete schema. Serialization borrows it without side effects.
struct Exclusive {
    path: PathBuf,
    _file: File,
}

impl Exclusive {
    fn acquire(path: PathBuf) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path)?;
        file.try_lock().map_err(io::Error::from)?;
        Ok(Self { path, _file: file })
    }
}

impl Serialize for Exclusive {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.path.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Exclusive {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let path = PathBuf::deserialize(deserializer)?;
        match Self::acquire(path) {
            Ok(owner) => { println!("DECODE acquired"); Ok(owner) }
            Err(err) => { println!("DECODE error={:?} {}", err.kind(), err); Err(D::Error::custom(err)) }
        }
    }
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let command = &*args[1];
    let root = Path::new(&args[2]);
    let db = root.join("store");
    if command == "resource-seed" {
        let store = DurableStore::<u64, Exclusive>::open(&db).unwrap();
        let value = Exclusive::acquire(root.join("lease")).unwrap();
        assert!(store.insert(17, value).unwrap().is_none());
        println!("ACK initial");
        match args[3].as_str() {
            "initial" => (),
            mode => {
                if mode == "checkpoint-before" { store.checkpoint().unwrap(); }
                assert!(store.set_expiration(&17, Some(Instant::now() + Duration::from_secs(86400))).unwrap());
                println!("ACK renewal");
                if mode == "checkpoint-after" { store.checkpoint().unwrap(); }
                assert!(store.read(&17, |entry| entry.is_some()).unwrap());
            }
        }
    } else if command == "resource-open" {
        match DurableStore::<u64, Exclusive>::open(&db) {
            Ok(store) => { assert!(store.read(&17, |entry| entry.is_some()).unwrap()); println!("OPEN ok live"); }
            Err(error) => { eprintln!("OPEN {:?}: {error}", error.kind()); std::process::exit(3); }
        }
    } else if command == "lease-check" {
        let _lease = Exclusive::acquire(root.join("lease")).unwrap();
        println!("OS lease available");
    } else if command == "seed" {
        let store = DurableStore::<u64,u64>::open_with_shards(&db,16).unwrap();
        for version in [4,5] {
            store.transaction([1,2], |_| ([Change::set(100+version), Change::set(200+version)], ())).unwrap();
        }
        println!("ACK pair 105/205");
    } else if command == "operate" {
        let mode = &*args[3];
        let store = DurableStore::<u64,u64>::open_with_shards(&db,16).unwrap();
        fs::write(root.join("armed"), b"").unwrap();
        let result = if mode == "append" {
            store.transaction([1,2], |_| ([Change::set(106), Change::set(206)], ()))
        } else { store.checkpoint() };
        if result.is_ok() { println!("OP ACK"); return; }
        let err = result.unwrap_err();
        assert_eq!(err.raw_os_error(), Some(5));
        assert!(store.read(&1, |_| panic!("read closure on poisoned handle")).is_err());
        assert!(store.read_many_dyn(&[&1,&2], |_| panic!("read_many closure on poisoned handle")).is_err());
        assert!(store.transaction::<2,()>([1,2], |_| panic!("transaction closure on poisoned handle")).is_err());
        assert!(store.insert(99,99).is_err());
        assert!(store.checkpoint().is_err());
        println!("EIO {:?}; poison refused read, dynamic read, transaction, insert, checkpoint", err.raw_os_error());
    } else if command == "verify" {
        let store = DurableStore::<u64,u64>::open(&db).unwrap();
        let version:u64 = args[3].parse().unwrap();
        assert_eq!(store.read(&1, |v| v.copied()).unwrap(), Some(100+version));
        assert_eq!(store.read(&2, |v| v.copied()).unwrap(), Some(200+version));
        assert_eq!(store.read(&99, |v| v.copied()).unwrap(), None);
        println!("RECOVER pair {}/{}; suffix absent", 100+version,200+version);
        store.insert(99,42).unwrap();
        println!("ACK fresh write after reopen");
    } else { panic!("unknown mode"); }
}
