use super::{Native, NativeBackend};
use std::{
    io,
    time::{Duration, Instant},
};

const SOURCE: &[u8] = b"pop:source";
const LATER: &[u8] = b"pop:later";
const SINGLE: &[u8] = b"pop:single";
const WRONG: &[u8] = b"pop:wrong";
const MISSING: &[u8] = b"pop:missing";
const ABSENT: &[u8] = b"pop:absent";
const KEYS: &[&[u8]] = &[SOURCE, LATER, SINGLE, WRONG, MISSING, ABSENT];

// The mutation exercise uses NativeBackend throughout. Only WATCH registration
// needs a test adapter because it belongs to the concrete storage API.
trait PopBackend: NativeBackend {
    #[cfg(feature = "key-watch")]
    fn watch_pop_keys(&self, keys: &[&[u8]]) -> io::Result<Vec<crate::KeyWatch>>;
}

impl PopBackend for crate::ByteStore {
    #[cfg(feature = "key-watch")]
    fn watch_pop_keys(&self, keys: &[&[u8]]) -> io::Result<Vec<crate::KeyWatch>> {
        self.watch_keys(keys)
    }
}

#[cfg(feature = "fixed-clock")]
impl<const SYNC: bool> PopBackend for crate::PersistentStore<SYNC> {
    #[cfg(feature = "key-watch")]
    fn watch_pop_keys(&self, keys: &[&[u8]]) -> io::Result<Vec<crate::KeyWatch>> {
        self.watch_keys(keys)
    }
}

#[derive(Debug, PartialEq)]
struct EntrySnapshot {
    bytes: Vec<u8>,
    expires_at: Option<Instant>,
    no_evict: bool,
}

fn snapshot(backend: &impl NativeBackend) -> io::Result<Vec<Option<EntrySnapshot>>> {
    let memory = backend.native_memory().expect("native memory metadata");
    KEYS.iter()
        .map(|key| {
            let value = backend.native_read(key, |value| value.map(<[u8]>::to_vec))?;
            let metadata = memory.key_memory(key)?;
            Ok(match (value, metadata) {
                (Some(bytes), Some(metadata)) => Some(EntrySnapshot {
                    bytes,
                    expires_at: metadata.expires_at,
                    no_evict: metadata.no_evict,
                }),
                (None, None) => None,
                _ => panic!("value and metadata disagree for {key:?}"),
            })
        })
        .collect()
}

#[cfg(feature = "key-watch")]
fn assert_watch_state(watches: &[crate::KeyWatch], unchanged: &[bool]) {
    assert_eq!(watches.len(), unchanged.len());
    let now = Instant::now();
    for (watch, expected) in watches.iter().zip(unchanged) {
        assert_eq!(watch.unchanged_at(now), *expected);
    }
}

fn assert_remaining_members(backend: &impl NativeBackend) -> io::Result<()> {
    let db = Native::new(backend);
    assert_eq!(
        db.zrange_withscores(SOURCE, 0, -1)?,
        [
            (b"a".to_vec(), 1.5),
            (b"b".to_vec(), 1.5),
            (b"middle".to_vec(), 2.),
        ]
    );
    assert_eq!(
        db.zrange_withscores(LATER, 0, -1)?,
        [(b"later-high".to_vec(), 9.)]
    );
    assert_eq!(db.get(WRONG)?, Some(b"plain string".to_vec()));
    for key in [SINGLE, MISSING, ABSENT] {
        assert!(!db.exists(key)?);
        assert_eq!(db.no_evict(key)?, None);
    }
    Ok(())
}

fn exercise(
    backend: &impl PopBackend,
    deadline: Instant,
) -> io::Result<Vec<Option<EntrySnapshot>>> {
    let db = Native::new(backend);
    db.zadd_multiple(
        SOURCE,
        &[
            (-7., b"first"),
            (1.5, b"a"),
            (1.5, b"b"),
            (2., b"middle"),
            (3., b"high"),
            (f64::INFINITY, b"last"),
        ],
    )?;
    db.zadd_multiple(
        LATER,
        &[(2., b"later-low"), (3., b"later-mid"), (9., b"later-high")],
    )?;
    db.zadd(SINGLE, b"only", -2.)?;
    db.set(WRONG, b"plain string")?;
    for (index, key) in [SOURCE, LATER, SINGLE, WRONG].into_iter().enumerate() {
        assert!(backend.native_expire(key, Some(deadline + Duration::from_secs(index as u64)))?);
        db.set_no_evict(key, key != LATER)?;
    }
    let before = snapshot(backend)?;
    for (index, key) in [SOURCE, LATER, SINGLE, WRONG].into_iter().enumerate() {
        let row = before[index].as_ref().unwrap();
        assert_eq!(
            row.expires_at,
            Some(deadline + Duration::from_secs(index as u64))
        );
        assert_eq!(row.no_evict, key != LATER);
        assert_eq!(db.no_evict(key)?, Some(key != LATER));
    }
    #[cfg(feature = "key-watch")]
    let original_watches = backend.watch_pop_keys(KEYS)?;

    // No-op and rejected operations preserve every key's raw representation,
    // exact deadline, protection bit and WATCH generation.
    for max in [false, true] {
        assert!(db.zpop(SOURCE, 0, max)?.is_empty());
        assert!(db.zpop(MISSING, 1, max)?.is_empty());
        assert!(db.zpop(WRONG, 1, max).is_err());
    }
    assert!(db.zmpop(&[MISSING, ABSENT], 1, false)?.is_none());
    assert!(db.zmpop(&[], 1, false).is_err());
    assert!(db.zmpop(&[SOURCE, LATER], 0, false).is_err());
    assert!(db.zmpop(&[MISSING, WRONG, SOURCE], 2, true).is_err());
    assert_eq!(snapshot(backend)?, before);
    #[cfg(feature = "key-watch")]
    assert_watch_state(&original_watches, &[true, true, true, true, true, true]);

    assert_eq!(db.zpop(SOURCE, 1, false)?, [(b"first".to_vec(), -7.)]);
    #[cfg(feature = "key-watch")]
    assert_watch_state(&original_watches, &[false, true, true, true, true, true]);
    #[cfg(feature = "key-watch")]
    let before_max = backend.watch_pop_keys(&[SOURCE, LATER])?;
    assert_eq!(
        db.zpop(SOURCE, 1, true)?,
        [(b"last".to_vec(), f64::INFINITY)]
    );
    #[cfg(feature = "key-watch")]
    assert_watch_state(&before_max, &[false, true]);

    #[cfg(feature = "key-watch")]
    let before_first_multi = backend.watch_pop_keys(&[SOURCE, LATER])?;
    assert_eq!(
        db.zmpop(&[MISSING, SOURCE, LATER, SOURCE], 1, true)?,
        Some((SOURCE.to_vec(), vec![(b"high".to_vec(), 3.)]))
    );
    #[cfg(feature = "key-watch")]
    assert_watch_state(&before_first_multi, &[false, true]);
    #[cfg(feature = "key-watch")]
    let before_second_multi = backend.watch_pop_keys(&[SOURCE, LATER])?;
    // The first nonempty key wins in caller order. A later wrong type must not
    // abort the already selected pop or mutate another declared key.
    assert_eq!(
        db.zmpop(&[MISSING, LATER, SOURCE, WRONG], 2, false)?,
        Some((
            LATER.to_vec(),
            vec![(b"later-low".to_vec(), 2.), (b"later-mid".to_vec(), 3.)]
        ))
    );
    #[cfg(feature = "key-watch")]
    assert_watch_state(&before_second_multi, &[true, false]);

    assert_eq!(db.zpop(SINGLE, 1, false)?, [(b"only".to_vec(), -2.)]);
    #[cfg(feature = "key-watch")]
    assert_watch_state(&original_watches, &[false, false, false, true, true, true]);
    assert_remaining_members(backend)?;
    let after = snapshot(backend)?;
    for index in [0, 1] {
        let old = before[index].as_ref().unwrap();
        let new = after[index].as_ref().unwrap();
        assert_eq!(new.expires_at, old.expires_at);
        assert_eq!(new.no_evict, old.no_evict);
    }
    assert_eq!(
        after[2], None,
        "the last member deletes its key and metadata"
    );
    assert_eq!(after[3], before[3], "wrong-type rows remain unchanged");
    assert_eq!(after[4..], before[4..]);
    Ok(after)
}

#[test]
fn sorted_pop_preserves_native_rows_metadata_and_watches() -> io::Result<()> {
    let store = crate::ByteStore::new(4);
    let expected = exercise(&store, Instant::now() + Duration::from_secs(600))?;
    assert_eq!(snapshot(&store)?, expected);
    Ok(())
}

#[cfg(feature = "fixed-clock")]
#[test]
fn sorted_pop_write_and_sync_reopen_preserve_complete_state() -> io::Result<()> {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
        time::SystemTime,
    };

    struct Directory(PathBuf);
    impl Directory {
        fn new() -> io::Result<Self> {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            loop {
                let path = std::env::temp_dir().join(format!(
                    "nazo-sorted-pop-lifecycle-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Ok(Self(path)),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(error),
                }
            }
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn run<const SYNC: bool>() -> io::Result<()> {
        let directory = Directory::new()?;
        let clock = crate::FixedClock::new();
        // Use the same exact mapping across reopen, including Windows' wall
        // clock tick grid. No TTL tolerance can hide a changed deadline.
        let deadline = clock
            .to_instant(SystemTime::now() + Duration::from_secs(600))
            .unwrap();
        let expected = {
            let store =
                crate::PersistentStore::<SYNC>::open_with_shards_and_clock(&directory.0, 4, clock)?;
            exercise(&store, deadline)?
        };
        {
            let reopened =
                crate::PersistentStore::<SYNC>::open_with_shards_and_clock(&directory.0, 4, clock)?;
            assert_remaining_members(&reopened)?;
            assert_eq!(snapshot(&reopened)?, expected);
        }
        Ok(())
    }

    run::<false>()?;
    run::<true>()
}
