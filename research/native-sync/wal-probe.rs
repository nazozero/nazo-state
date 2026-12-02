use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Serialize, Serializer, ser::Error};
use std::path::Path;

const SIZES: [usize; 8] = [0, 1, 64, 127, 128, 4096, 16384, 65535];

#[derive(Deserialize)]
#[serde(transparent)]
struct Value(Vec<u8>);

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        if self.0 == b"reject-encoding" {
            return Err(S::Error::custom("fixture serializer rejection"));
        }
        self.0.serialize(ser)
    }
}

fn data(length: usize) -> Value {
    Value((0..length).map(|i| (i % 251) as u8).collect())
}

fn verify(store: &DurableStore<u32, Value>) -> std::io::Result<()> {
    for (k, size) in SIZES.into_iter().enumerate() {
        let expected = match k {
            0 => Some(data(80)),
            1 => Some(data(4096)),
            2 => None,
            _ => Some(data(size)),
        };
        assert!(store.read(&(k as u32), |seen| {
            seen.map(|v| &v.0) == expected.as_ref().map(|v| &v.0)
        })?);
    }
    assert!(store.read(&77, |v| v.is_none())?);
    Ok(())
}

fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next().expect("write or read");
    let path = args.next().expect("owned persistence directory");
    let root = Path::new(&path);
    let store = DurableStore::<u32, Value>::open(root)?;
    if command == "write" {
        for (k, size) in SIZES.into_iter().enumerate() {
            store.insert(k as u32, data(size))?;
        }
        let before = std::fs::read(root.join("state.wal"))?;
        assert!(store.insert(77, Value(b"reject-encoding".to_vec())).is_err());
        assert_eq!(std::fs::read(root.join("state.wal"))?, before);
        assert!(store.read(&77, |v| v.is_none())?);
        store.transaction([0, 1], |_| ([Change::set(data(80)), Change::set(data(4096))], ()))?;
        assert_eq!(store.remove_many_owned(vec![2, 20, 2])?, 1);
    } else {
        assert_eq!(command, "read");
    }
    verify(&store)?;
    println!("{{\"payloads_verified\":8,\"transaction\":true,\"owned_remove\":true,\"encoding_failure_unpublished\":{}}}",command=="write");
    Ok(())
}

