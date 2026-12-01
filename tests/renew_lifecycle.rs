#![cfg(feature = "persistence")]

use nazo_state::DurableStore;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fs::{self, File};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Lease(PathBuf, File);

impl Lease {
    fn acquire(path: PathBuf) -> std::io::Result<Self> {
        let file = File::options().read(true).write(true).open(&path)?;
        file.try_lock().map_err(std::io::Error::from)?;
        Ok(Self(path, file))
    }
}

impl Serialize for Lease {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Lease {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::acquire(PathBuf::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

#[test]
fn renewal_replay_transfers_exclusive_value_and_keeps_old_put_errors() {
    let root = std::env::temp_dir().join(format!("nazo-renew-replay-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let lease = root.join("lease");
    File::create(&lease).unwrap();
    let db = root.join("db");
    let wal = db.join("state.wal");
    type Db = DurableStore<u64, Lease>;
    {
        let store = Db::open(&db).unwrap();
        store
            .insert(1, Lease::acquire(lease.clone()).unwrap())
            .unwrap();
        store
            .set_expiration_releasing_owner(&1, Some(Instant::now() + Duration::from_secs(3600)))
            .unwrap();
        store.set_expiration_releasing_owner(&1, None).unwrap();
    }
    let original = fs::read(&wal).unwrap();
    for _ in 0..2 {
        let store = Db::open(&db).unwrap();
        assert!(store.read(&1, |v| v.unwrap().1.metadata().is_ok()).unwrap());
        assert!(Lease::acquire(lease.clone()).is_err());
    }
    assert_eq!(fs::read(&wal).unwrap(), original);

    // Construct two regular, checksummed Puts, exactly the legacy history.
    let frame_len = u64::from_le_bytes(original[8..16].try_into().unwrap()) as usize;
    let end = 28 + frame_len;
    let mut legacy = original[..end].to_vec();
    legacy.extend_from_slice(&original[8..end]);
    fs::write(&wal, &legacy).unwrap();
    assert_eq!(
        Db::open(&db).err().unwrap().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(fs::read(&wal).unwrap(), legacy);
    drop(Lease::acquire(lease.clone()).unwrap());

    // A valid prefix plus an incomplete renewal must recover only the prefix.
    let second_len = u64::from_le_bytes(original[end..end + 8].try_into().unwrap()) as usize;
    fs::write(&wal, &original[..end + 20 + second_len - 1]).unwrap();
    let store = Db::open(&db).unwrap();
    assert!(store.read(&1, |v| v.is_some()).unwrap());
    assert_eq!(fs::read(&wal).unwrap(), original[..end]);
    drop(store);

    // A complete frame with bad CRC must fail without changing any bytes.
    let mut damaged = original.clone();
    damaged[end + 20 + 2] ^= 1;
    fs::write(&wal, &damaged).unwrap();
    assert_eq!(
        Db::open(&db).err().unwrap().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(fs::read(&wal).unwrap(), damaged);
    drop(Lease::acquire(lease).unwrap());
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn panic_decoding_a_tagged_renewal_releases_the_directory_and_preserves_the_wal() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static DECODES: AtomicUsize = AtomicUsize::new(0);

    #[derive(Serialize)]
    struct Panics(u8);
    impl<'de> Deserialize<'de> for Panics {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            let value = u8::deserialize(d)?;
            if DECODES.fetch_add(1, Ordering::Relaxed) == 1 {
                panic!("second decode");
            }
            Ok(Panics(value))
        }
    }

    let root = std::env::temp_dir().join(format!("nazo-renew-panic-{}", std::process::id()));
    let store = DurableStore::<u8, Panics>::open(&root).unwrap();
    store.insert(1, Panics(7)).unwrap();
    store.set_expiration_releasing_owner(&1, None).unwrap();
    drop(store);
    let path = root.join("state.wal");
    let before = fs::read(&path).unwrap();
    assert!(std::panic::catch_unwind(|| DurableStore::<u8, Panics>::open(&root)).is_err());
    assert_eq!(before, fs::read(&path).unwrap());
    let store = DurableStore::<u8, Panics>::open(&root).unwrap();
    assert_eq!(store.read(&1, |v| v.unwrap().0).unwrap(), 7);
    drop(store);
    fs::remove_dir_all(root).unwrap();
}
