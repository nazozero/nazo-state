// af3f425 production recovery. All complete frames are emitted through public
// mutation APIs. Winner-only controls deliberately copy just one genuine frame.
use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use std::cell::RefCell;
use std::fs;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Default)]
enum Mode {
    #[default]
    Accept,
    Reject(u8),
    Panic(u8),
}

#[derive(Default)]
struct Trace {
    mode: Mode,
    events: Vec<String>,
    constructed: Vec<u8>,
}

thread_local! { static TRACE: RefCell<Trace> = RefCell::default(); }

fn reset(mode: Mode) {
    TRACE.with_borrow_mut(|trace| *trace = Trace { mode, ..Trace::default() });
}

// Non-Clone. Decoded values acquire an observable native incarnation. Input
// values have serial zero so constructing the fixture never records a replay.
struct Value {
    tag: u8,
    serial: usize,
}

impl Value {
    fn input(tag: u8) -> Self {
        Self { tag, serial: 0 }
    }
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.tag.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let tag = u8::deserialize(deserializer)?;
        TRACE.with_borrow_mut(|trace| {
            trace.events.push(format!("try{tag}"));
            match trace.mode {
                Mode::Reject(rejected) if rejected == tag => return Err(D::Error::custom("user rejection")),
                Mode::Panic(rejected) if rejected == tag => panic!("user panic at {tag}"),
                _ => {}
            }
            trace.constructed.push(tag);
            let serial = trace.constructed.iter().filter(|&&value| value == tag).count();
            trace.events.push(format!("new{tag}.{serial}"));
            Ok(Self { tag, serial })
        })
    }
}

impl Drop for Value {
    fn drop(&mut self) {
        if self.serial != 0 {
            TRACE.with_borrow_mut(|trace| trace.events.push(format!("drop{}.{}", self.tag, self.serial)));
        }
    }
}

type Store = DurableStore<u8, Value>;

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("nazo-history-{}-{nonce}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn generate(write: impl FnOnce(&Store)) -> Vec<u8> {
    reset(Mode::Accept);
    let dir = Dir::new();
    let store = Store::open_with_shards(&dir.0, 4).unwrap();
    write(&store);
    drop(store);
    fs::read(dir.0.join("state.wal")).unwrap()
}

fn frames(bytes: &[u8]) -> Vec<&[u8]> {
    assert_eq!(&bytes[..8], b"NZSTATE1");
    let mut position = 8;
    let mut result = Vec::new();
    while position < bytes.len() {
        let size = u64::from_le_bytes(bytes[position..position + 8].try_into().unwrap()) as usize;
        let end = position + 20 + size;
        result.push(&bytes[position..end]);
        position = end;
    }
    result
}

fn materialize(frame: &[u8]) -> Vec<u8> {
    [b"NZSTATE1".as_slice(), frame].concat()
}

fn result(path: &Path) -> String {
    match catch_unwind(AssertUnwindSafe(|| Store::open_with_shards(path, 4))) {
        Ok(Ok(store)) => {
            let mut retained = Vec::new();
            for key in 0..3 {
                if let Some((tag, serial)) = store.read(&key, |v| v.map(|v| (v.tag, v.serial))).unwrap() {
                    retained.push(format!("{key}={tag}.{serial}"));
                }
            }
            format!("ok({})", retained.join(","))
        }
        Ok(Err(error)) => {
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            if error.to_string() == "journal frame checksum mismatch" {
                "crc".to_owned()
            } else {
                assert!(matches!(error.get_ref().and_then(|e| e.downcast_ref::<postcard::Error>()), Some(postcard::Error::SerdeDeCustom)));
                "serde".to_owned()
            }
        }
        Err(payload) => {
            let message = payload.downcast_ref::<String>().expect("unexpected panic payload");
            assert_eq!(message, "user panic at 5");
            "panic5".to_owned()
        }
    }
}

fn check(case: &str, bytes: &[u8], mode: Mode, expected: &str, expected_events: &str, disk: &[u8]) {
    let dir = Dir::new();
    let path = dir.0.join("state.wal");
    fs::write(&path, bytes).unwrap();
    reset(mode);
    let observed = result(&dir.0);
    let events = TRACE.with_borrow(|trace| trace.events.join(" "));
    assert_eq!(observed, expected, "{case}");
    assert_eq!(events, expected_events, "{case}");
    assert_eq!(fs::read(&path).unwrap(), disk, "{case}: disk");
    if matches!(observed.as_str(), "serde" | "panic5" | "crc") {
        reset(Mode::Accept);
        // A second open on the same image must not see a leaked directory lock.
        if let Err(error) = Store::open_with_shards(&dir.0, 4) {
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
    }
    println!("{case}\t{observed}\t{events}\t{}\t{}", bytes.len(), disk.len());
}

fn main() {
    println!("case\topen_and_first_reads\tnative_trace_through_close\tinput_bytes\tpost_open_bytes");
    let history = generate(|s| {
        s.insert(0, Value::input(7)).unwrap();
        s.insert(0, Value::input(9)).unwrap();
    });
    let compact = materialize(frames(&history)[1]);
    check("old_error", &history, Mode::Reject(7), "serde", "try7", &history);
    check("winner_only_control", &compact, Mode::Reject(7), "ok(0=9.1)", "try9 new9.1 drop9.1", &compact);

    let identical = generate(|s| {
        s.insert(0, Value::input(7)).unwrap();
        s.insert(0, Value::input(7)).unwrap();
    });
    let records = frames(&identical);
    assert_eq!(records[0], records[1]);
    let filtered = materialize(records[1]);
    check("genuine_equal_frames", &identical, Mode::Accept, "ok(0=7.2)", "try7 new7.1 try7 new7.2 drop7.1 drop7.2", &identical);
    check("identical_winner_control", &filtered, Mode::Accept, "ok(0=7.1)", "try7 new7.1 drop7.1", &filtered);

    let mut bad_second = history.clone();
    let offset = 8 + frames(&history)[0].len() + 16;
    bad_second[offset] ^= 1;
    check("prior_error_before_later_crc", &bad_second, Mode::Reject(7), "serde", "try7", &bad_second);
    check("accept_prior_then_later_crc", &bad_second, Mode::Accept, "crc", "try7 new7.1 drop7.1", &bad_second);
    let mut bad_first = history.clone();
    bad_first[8 + 16] ^= 1;
    check("current_crc_before_decode", &bad_first, Mode::Reject(7), "crc", "", &bad_first);

    let txn = generate(|s| {
        s.insert(0, Value::input(3)).unwrap();
        s.transaction([1, 2], |_| ([Change::set(Value::input(4)), Change::set(Value::input(5))], ())).unwrap();
        s.insert(2, Value::input(6)).unwrap();
    });
    check("overwritten_tx_member_error", &txn, Mode::Reject(5), "serde", "try3 new3.1 try4 new4.1 try5 drop4.1 drop3.1", &txn);
    check("overwritten_tx_member_panic", &txn, Mode::Panic(5), "panic5", "try3 new3.1 try4 new4.1 try5 drop4.1 drop3.1", &txn);
    let records = frames(&txn);
    let predecessor = materialize(records[0]);
    let torn = [predecessor.as_slice(), &records[1][..records[1].len() - 1]].concat();
    check("torn_tx_no_partial_member", &torn, Mode::Panic(5), "ok(0=3.1)", "try3 new3.1 drop3.1", &predecessor);

    // Generate the future deadline just before insert. Verify a deadline-bearing
    // Put was emitted, then wait until after expiry before opening either image.
    let mut deadline = Instant::now();
    let ttl = generate(|s| {
        deadline = Instant::now() + Duration::from_secs(1);
        s.insert_until(0, Value::input(8), deadline).unwrap();
    });
    let records = frames(&ttl);
    assert_eq!(records.len(), 1);
    assert_eq!(&records[0][20..25], &[1, 0, 0, 8, 1]);
    std::thread::sleep(deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(30));
    check("expired_put_error", &ttl, Mode::Reject(8), "serde", "try8", &ttl);
    check("expired_put_construct_drop", &ttl, Mode::Accept, "ok()", "try8 new8.1 drop8.1", &ttl);
}
