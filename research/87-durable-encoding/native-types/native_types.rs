use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Serialize, Serializer};
use std::fs;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
struct Key {
    namespace: u16,
    name: String,
}

fn key(name: &str) -> Key {
    Key {
        namespace: 65535,
        name: name.to_owned(),
    }
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Record {
    name: String,
    samples: Vec<Option<(i64, u128)>>,
    flags: [bool; 3],
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
enum Value {
    Unit,
    Bytes(Vec<u8>),
    Signed(i64),
    Structured { revision: u64, data: Record },
    Refused(#[serde(serialize_with = "refuse")] u8),
}

fn refuse<S: Serializer>(_: &u8, _: S) -> Result<S::Ok, S::Error> {
    Err(serde::ser::Error::custom(
        "fixture refuses this ordinary value",
    ))
}

fn value(revision: u64) -> Value {
    Value::Structured {
        revision,
        data: Record {
            name: "状态/Δ".to_owned(),
            samples: vec![Some((i64::MIN, u128::MAX)), None, Some((0, 1))],
            flags: [true, false, true],
        },
    }
}

type Store = DurableStore<Key, Value>;

fn expect(store: &Store, name: &str, want: Option<Value>) -> io::Result<()> {
    store.read(&key(name), |got| {
        assert_eq!(got, want.as_ref(), "key={name:?}")
    })
}

fn deadline(store: &Store, name: &str) -> io::Result<Option<Instant>> {
    store.update(key(name), |entry| {
        (Change::Keep, entry.expect("live key").expires_at)
    })
}

fn frames(dir: &Path, format: &str) -> io::Result<usize> {
    let data = fs::read(dir.join("state.wal"))?;
    let (magic, head, crc_pos): (&[u8], usize, usize) = match format {
        "v1" => (b"NZSTATE1", 20, 16),
        "f12" => (b"NZE87F12", 12, 4),
        _ => panic!("unknown format"),
    };
    assert_eq!(&data[..8], magic);
    let mut at = 8;
    let mut count = 0;
    while at < data.len() {
        let input = &data[at..];
        let n = if format == "v1" {
            let n = u64::from_le_bytes(input[..8].try_into().unwrap());
            assert_eq!(!n, u64::from_le_bytes(input[8..16].try_into().unwrap()));
            usize::try_from(n).unwrap()
        } else {
            let n = u32::from_le_bytes(input[..4].try_into().unwrap());
            assert!(n != u32::MAX, "fixture has small payloads only");
            assert_eq!(!n, u32::from_le_bytes(input[8..12].try_into().unwrap()));
            n as usize
        };
        let payload = &input[head..head + n];
        let crc = u32::from_le_bytes(input[crc_pos..crc_pos + 4].try_into().unwrap());
        assert_eq!(crc32fast::hash(payload), crc);
        at += head + n;
        count += 1;
    }
    assert_eq!(at, data.len());
    Ok(count)
}

fn populate(dir: &Path, format: &str) -> io::Result<()> {
    let s = Store::open_with_shards(dir, 4)?;
    s.insert(key("record"), value(1))?;
    s.insert(key("delete"), Value::Signed(i64::MAX))?;
    s.insert(key(""), Value::Bytes(vec![]))?;
    s.insert(key("unit"), Value::Unit)?;
    s.insert(key("elapsed"), Value::Signed(-99))?;
    assert!(s.set_expiration(
        &key("elapsed"),
        Some(Instant::now() - Duration::from_secs(1))
    )?);
    expect(&s, "elapsed", None)?;

    let earlier = Instant::now() + Duration::from_secs(2);
    let later = earlier + Duration::from_secs(3600);
    s.insert_until(key("natural"), Value::Bytes(vec![0, 255]), earlier)?;
    s.insert_until(key("persist"), value(17), earlier)?;
    s.insert_until(key("renew"), value(23), earlier)?;
    assert!(s.set_expiration(&key("persist"), None)?);
    assert!(s.set_expiration(&key("renew"), Some(later))?);
    assert!(!s.set_expiration(&key("missing"), None)?);

    let before = frames(dir, format)?;
    s.transaction(
        [key("record"), key("delete"), key(""), key("future")],
        |[a, b, c, d]| {
            assert_eq!(a.unwrap().value, &value(1));
            assert_eq!(b.unwrap().value, &Value::Signed(i64::MAX));
            assert_eq!(c.unwrap().value, &Value::Bytes(vec![]));
            assert!(d.is_none());
            (
                [
                    Change::set(value(u64::MAX)),
                    Change::Delete,
                    Change::Keep,
                    Change::until(Value::Signed(i64::MIN), later),
                ],
                (),
            )
        },
    )?;
    assert_eq!(frames(dir, format)?, before + 1);

    let original = fs::read(dir.join("state.wal"))?;
    let failed = s
        .transaction([key("record"), key("rejected"), key("unit")], |_| {
            (
                [
                    Change::set(value(8)),
                    Change::set(Value::Refused(11)),
                    Change::Delete,
                ],
                (),
            )
        })
        .unwrap_err();
    assert_eq!(failed.kind(), io::ErrorKind::InvalidData);
    assert_eq!(fs::read(dir.join("state.wal"))?, original);
    expect(&s, "record", Some(value(u64::MAX)))?;
    expect(&s, "rejected", None)?;
    expect(&s, "unit", Some(Value::Unit))?;
    // Reuse the failed key and same store handle; this write must be durable.
    s.insert(key("rejected"), Value::Signed(0))?;
    assert_eq!(frames(dir, format)?, before + 2);
    drop(s);
    // The deadline must have elapsed at subsequent public opens. This sleep is
    // never a latency observation and both formats execute the same operations.
    std::thread::sleep(
        earlier.saturating_duration_since(Instant::now()) + Duration::from_millis(75),
    );
    println!(
        "{format} populate mixed_frames=1 rejected_transaction_delta_bytes=0 healthy_retry_frames=1"
    );
    Ok(())
}

fn verify(dir: &Path, format: &str, maintenance: bool) -> io::Result<()> {
    let s = Store::open_with_shards(dir, 4)?;
    for (name, want) in [
        ("record", Some(value(u64::MAX))),
        ("delete", None),
        ("", Some(Value::Bytes(vec![]))),
        ("unit", Some(Value::Unit)),
        ("elapsed", None),
        ("natural", None),
        ("persist", Some(value(17))),
        ("renew", Some(value(23))),
        ("future", Some(Value::Signed(i64::MIN))),
        ("rejected", Some(Value::Signed(0))),
    ] {
        expect(&s, name, want)?;
    }
    assert_eq!(s.resident_len()?, 7);
    assert_eq!(deadline(&s, "persist")?, None);
    for name in ["renew", "future"] {
        let time = deadline(&s, name)?.expect("deadline survives reopen");
        assert!(time > Instant::now());
    }
    if maintenance {
        s.sweep(4)?;
        s.shrink_to_fit()?;
        s.checkpoint()?;
    }
    assert_eq!(frames(dir, format)?, 1);
    println!(
        "{format} phase={} checked_keys=10 resident=7 active_deadlines=2 persisted_without_ttl=1 checkpoint_frames=1",
        if maintenance {
            "reopen_and_checkpoint"
        } else {
            "reopen_checkpoint"
        }
    );
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let dir = Path::new(&args[2]);
    match args[1].as_str() {
        "populate" => populate(dir, &args[3]),
        "maintain" => verify(dir, &args[3], true),
        "verify" => verify(dir, &args[3], false),
        _ => panic!("expected populate, maintain, or verify"),
    }
}
