use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::{cell::Cell, fs, io, path::Path};

// The order of 128 distinct keys in the pinned first frame. This is a legal
// argument to the production transaction API, independent of its hash seed.
const KEYS: [u64; 128] = [
    28,63,120,47,57,40,49,94,76,34,26,43,125,53,67,92,
    13,101,1,116,103,15,27,54,0,127,81,18,102,124,75,117,
    104,16,80,5,12,79,9,59,95,82,96,114,126,44,85,123,
    108,21,119,70,39,61,77,66,122,22,23,64,46,69,111,41,
    51,73,20,38,45,33,30,110,17,11,36,60,112,115,35,42,
    10,87,98,19,72,78,71,48,106,29,6,99,68,55,37,25,
    62,50,2,24,83,14,74,3,86,31,105,65,107,109,4,89,
    121,88,56,84,90,93,8,100,58,113,91,118,32,7,52,97,
];
const TARGET: u64 = 97;
const SENTINEL: u64 = 1729;

struct Value(u64);
thread_local! {
    static DECODES: Cell<usize> = const { Cell::new(0) };
    static SENTINELS: Cell<usize> = const { Cell::new(0) };
}
impl Serialize for Value {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}
impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let n = u64::deserialize(d)?;
        DECODES.set(DECODES.get() + 1);
        if n == SENTINEL {
            let count = SENTINELS.replace(SENTINELS.get() + 1);
            if count != 0 {
                return Err(D::Error::custom("duplicate sentinel during replay"));
            }
        }
        Ok(Self(n))
    }
}
type Db = DurableStore<u64, Value>;

fn check(path: &Path, should_open: bool) -> io::Result<()> {
    DECODES.set(0);
    SENTINELS.set(0);
    let result = Db::open_with_shards(path, 16).and_then(|db| {
        assert_eq!(db.resident_len()?, 128);
        db.read(&TARGET, |v| v.map(|v| v.0))
    });
    let calls = DECODES.get();
    let sentinels = SENTINELS.get();
    if should_open {
        assert_eq!(result?, Some(SENTINEL));
        assert_eq!((calls, sentinels), (129, 1));
        println!("old: first native read=1729, value decode attempts={calls}, sentinel attempts={sentinels}");
    } else {
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!((calls, sentinels), (129, 2));
        println!("{}: InvalidData before first native read, value decode attempts={calls}, sentinel attempts={sentinels}", path.file_name().unwrap().to_string_lossy());
    }
    Ok(())
}
fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    assert_eq!(args.len(), 3, "usage: collision ARCHIVED_IMAGES NEW_WORK_DIR");
    let images = Path::new(&args[1]);
    let work = Path::new(&args[2]);
    fs::create_dir(work)?;
    // Between these two actual production transactions there is no checkpoint,
    // file copying, direct byte write or deserialization.
    let genuine = work.join("genuine");
    let db = Db::open_with_shards(&genuine, 16)?;
    db.transaction(KEYS, |_| {
        (KEYS.map(|k| Change::set(Value(if k == TARGET { SENTINEL } else { k }))), ())
    })?;
    assert!(db.insert(TARGET, Value(SENTINEL))?.is_some());
    drop(db);
    let generated = fs::read(genuine.join("state.wal"))?;
    assert_eq!(generated.len(), 569);
    assert_eq!(generated, fs::read(images.join("new.wal"))?);
    println!("two genuine production transactions: 569 bytes identical to archived new.wal");
    for case in ["old", "new"] {
        let path = work.join(case);
        fs::create_dir(&path)?;
        fs::copy(images.join(format!("{case}.wal")), path.join("state.wal"))?;
        check(&path, case == "old")?;
    }
    check(&genuine, false)
}
