//! Run with `cargo run --offline --features persistence --example locator_contract`
//! in the af3f425 source tree. Standard library and existing crate dependencies only.
use nazo_state::DurableStore;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

#[derive(Debug, Serialize, Deserialize)]
struct Key(String);

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }
}
impl Eq for Key {}

impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Fixed for this process and identical for every pair of equal keys.
        static SALT: OnceLock<u8> = OnceLock::new();
        SALT.get_or_init(|| env::var("NAZO_TEST_SALT").unwrap().parse().unwrap())
            .hash(state);
        self.0.to_ascii_lowercase().hash(state);
    }
}

// Use the same specified deterministic hasher in both processes.
struct Fnv(u64);
impl Fnv {
    fn new() -> Self {
        Self(0xcbf29ce484222325)
    }
    fn bucket(self) -> u8 {
        (self.finish() % 64) as u8
    }
}
impl Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
    }
}

fn routes(k: &Key) -> (u8, u8) {
    let mut serialized = Fnv::new();
    serialized.write(&postcard::to_stdvec(k).unwrap());
    let mut hashed = Fnv::new();
    k.hash(&mut hashed);
    (serialized.bucket(), hashed.bucket())
}

fn child(op: &str, dir: &Path) -> u8 {
    let upper = Key("A".to_owned());
    let lower = Key("a".to_owned());
    let (su, hu) = routes(&upper);
    let (sl, hl) = routes(&lower);
    assert_eq!(upper, lower);
    assert_ne!(su, sl, "equal aliases route apart by serialized bytes");
    assert_eq!(hu, hl, "equal keys must hash alike within this process");
    let store = DurableStore::<Key, u64>::open(dir).unwrap();
    match op {
        "write" => assert_eq!(store.insert(upper, 41).unwrap(), None),
        "recover" => {
            assert_eq!(store.read(&lower, |v| v.copied()).unwrap(), Some(41));
            let duplicate = store.transaction([upper, lower], |_| -> ([_; 2], ()) {
                panic!("callback must not execute for duplicate logical keys");
            });
            assert_eq!(
                duplicate.unwrap_err().kind(),
                std::io::ErrorKind::InvalidInput
            );
            assert_eq!(store.insert(Key("a".into()), 42).unwrap(), Some(41));
        }
        _ => panic!("invalid child operation"),
    }
    println!("serde(A)={su} serde(a)={sl} hash={hu}");
    hu
}

fn main() {
    let args: Vec<_> = env::args_os().collect();
    if args.len() == 3 {
        let bucket = child(args[1].to_str().unwrap(), Path::new(&args[2]));
        println!("{bucket}");
        return;
    }
    let parent = env::temp_dir().join(format!("nazo-locator-{}", std::process::id()));
    fs::create_dir(&parent).unwrap();
    let run = |op: &str, salt: &str| {
        let out = Command::new(env::current_exe().unwrap())
            .arg(op)
            .arg(&parent)
            .env("NAZO_TEST_SALT", salt)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let report = String::from_utf8(out.stdout).unwrap();
        let mut lines = report.lines();
        println!("{op} salt={salt} {}", lines.next().unwrap());
        lines.next().unwrap().parse::<u8>().unwrap()
    };
    let before = run("write", "1");
    let after = run("recover", "2");
    assert_ne!(before, after, "a valid Hash key changes bucket across runs");
    fs::remove_dir_all(parent).unwrap();
}
