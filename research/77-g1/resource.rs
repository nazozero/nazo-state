use nazo_state::DurableStore;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Owner(PathBuf, File);

impl Owner {
    fn acquire(path: PathBuf) -> io::Result<Self> {
        let lease = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)?;
        lease.try_lock().map_err(io::Error::from)?;
        Ok(Self(path, lease))
    }
}
impl Serialize for Owner {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}
impl<'de> Deserialize<'de> for Owner {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let path = PathBuf::deserialize(d)?;
        println!("construct {}", path.file_name().unwrap().to_string_lossy());
        Self::acquire(path).map_err(|err| {
            eprintln!("lease construction error {:?} {err}", err.kind());
            D::Error::custom(err)
        })
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let root = Path::new(&args[2]);
    let db = root.join("wal");
    if args[1] == "lease" {
        let _first = Owner::acquire(root.join("first")).unwrap();
        let _second = Owner::acquire(root.join("second")).unwrap();
        println!("both OS resources independently available");
        return;
    }
    let opened = DurableStore::<u64, Owner>::open(&db);
    if args[1] == "open" {
        match opened {
            Ok(s) => {
                for k in [11, 22] {
                    assert!(s.read(&k, |x| x.is_some()).unwrap())
                }
                let files: [String; 2] = [11, 22].map(|k| {
                    s.read(&k, |v| {
                        v.unwrap()
                            .0
                            .file_name()
                            .unwrap()
                            .to_str()
                            .unwrap()
                            .to_string()
                    })
                    .unwrap()
                });
                println!("open both {} {}", files[0], files[1]);
            }
            Err(e) => {
                eprintln!("open {:?} {e}", e.kind());
                std::process::exit(3);
            }
        }
        return;
    }
    let s = opened.unwrap();
    s.replace_many_owned(vec![
        (11, Owner::acquire(root.join("loser")).unwrap()),
        (22, Owner::acquire(root.join("second")).unwrap()),
        (11, Owner::acquire(root.join("first")).unwrap()),
    ])
    .unwrap();
    assert!(Owner::acquire(root.join("loser")).is_ok());
    println!("ACK batch; duplicate loser released");
    if args[1] == "reuse" {
        assert_eq!(s.remove_many_owned(vec![22, 22, 11, 99]).unwrap(), 2);
        println!("ACK remove two owners");
        s.replace_many_owned(vec![
            (11, Owner::acquire(root.join("second")).unwrap()),
            (22, Owner::acquire(root.join("first")).unwrap()),
        ])
        .unwrap();
        println!("ACK reuse both leases on swapped keys");
    } else if args[1] != "batch" {
        assert!(
            s.set_expiration(&11, Some(Instant::now() + Duration::from_secs(86400)))
                .unwrap()
        );
        println!("ACK TTL");
    }
    if args[1] == "checkpoint" {
        s.checkpoint().unwrap();
        println!("ACK checkpoint");
    }
    for k in [11, 22] {
        assert!(s.read(&k, |x| x.unwrap().1.metadata().is_ok()).unwrap());
    }
}
