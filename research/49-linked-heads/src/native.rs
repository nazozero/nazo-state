//! Native typed front end. The persisted bucket is an address, never key identity.
//! Open decodes every live bucket and reconstructs exceptions to this process's Hash route.
use crate::disk::Disk;
use crate::format::{Bucket, Cell};
use serde::{Serialize, de::DeserializeOwned};
use std::borrow::Borrow;
use std::collections::{BTreeMap, HashMap, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::io;
use std::path::Path;
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicUsize, Ordering},
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub struct EntryRef<'a, V> {
    pub value: &'a V,
    pub expires_at: Option<Instant>,
}

pub enum Change<V> {
    Keep,
    Put {
        value: V,
        expires_at: Option<Instant>,
    },
    Delete,
}

impl<V> Change<V> {
    pub fn set(value: V) -> Self {
        Self::Put {
            value,
            expires_at: None,
        }
    }
    pub fn until(value: V, deadline: Instant) -> Self {
        Self::Put {
            value,
            expires_at: Some(deadline),
        }
    }
}

struct Row<V> {
    wire_key: Vec<u8>,
    value: V,
    expires_at: Option<Instant>,
}

impl<V> Row<V> {
    fn live(&self, now: Instant) -> bool {
        self.expires_at.is_none_or(|deadline| now < deadline)
    }
}

struct Lane<K, V> {
    image: Bucket,
    rows: HashMap<K, Row<V>>,
}

pub struct Native<K, V> {
    disk: Disk,
    lanes: Vec<Mutex<Lane<K, V>>>,
    exceptions: HashMap<K, usize>,
    sweep_cursor: AtomicUsize,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn codec(error: postcard::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> io::Result<T> {
    let (value, rest) = postcard::take_from_bytes(bytes).map_err(codec)?;
    if !rest.is_empty() {
        return Err(invalid("trailing native bytes"));
    }
    Ok(value)
}

fn fresh<Q: Hash + ?Sized>(q: &Q, count: usize) -> usize {
    let mut hasher = DefaultHasher::new();
    q.hash(&mut hasher);
    (hasher.finish() % count as u64) as usize
}

fn next_image(current: &Bucket) -> io::Result<Bucket> {
    let generation = current
        .generation
        .checked_add(1)
        .ok_or_else(|| invalid("bucket generation exhausted"))?;
    let mut image = current.clone();
    image.generation = generation;
    Ok(image)
}

// Cell.expiry stores Unix seconds. Timed cells carry subsecond nanoseconds in
// the first four value bytes. This preserves absolute UTC and nanosecond precision.
fn contents(cell: &Cell) -> io::Result<(Option<SystemTime>, &[u8])> {
    let Some(seconds) = cell.expiry else {
        return Ok((None, &cell.value));
    };
    let (nanos, bytes) = cell
        .value
        .split_at_checked(4)
        .ok_or_else(|| invalid("missing expiry nanos"))?;
    let nanos = u32::from_le_bytes(nanos.try_into().unwrap());
    if nanos >= 1_000_000_000 {
        return Err(invalid("invalid expiry nanos"));
    }
    let time = UNIX_EPOCH
        .checked_add(Duration::new(seconds, nanos))
        .ok_or_else(|| invalid("UTC expiry out of range"))?;
    Ok((Some(time), bytes))
}

fn cell(
    bytes: &[u8],
    deadline: Option<Instant>,
    wall: SystemTime,
    mono: Instant,
) -> io::Result<Cell> {
    let Some(deadline) = deadline else {
        return Ok(Cell {
            value: bytes.to_vec(),
            expiry: None,
        });
    };
    let time = wall
        .checked_add(deadline.saturating_duration_since(mono))
        .ok_or_else(|| invalid("UTC expiry out of range"))?
        .duration_since(UNIX_EPOCH)
        .map_err(|_| invalid("UTC expiry before epoch"))?;
    let mut value = Vec::with_capacity(4 + bytes.len());
    value.extend(time.subsec_nanos().to_le_bytes());
    value.extend(bytes);
    Ok(Cell {
        value,
        expiry: Some(time.as_secs()),
    })
}

impl<K, V> Native<K, V>
where
    K: Eq + Hash + Serialize + DeserializeOwned,
    V: Serialize + DeserializeOwned,
{
    pub fn create(path: &Path, count: u32, schema: u64) -> io::Result<Self> {
        let (disk, images) = Disk::create(path, count, schema)?;
        Self::from_images(disk, images, count)
    }

    pub fn open(path: &Path, count: u32, schema: u64) -> io::Result<Self> {
        let (disk, images) = Disk::open(path, count, schema)?;
        Self::from_images(disk, images, count)
    }

    fn from_images(disk: Disk, images: Vec<Bucket>, count: u32) -> io::Result<Self> {
        if count == 0 || images.len() != count as usize {
            return Err(invalid("wrong bucket count"));
        }
        let mut lanes = Vec::with_capacity(images.len());
        let mut exceptions = HashMap::new();
        let wall = SystemTime::now();
        let mono = Instant::now();
        for (id, image) in images.into_iter().enumerate() {
            if image.id as usize != id {
                return Err(invalid("wrong bucket identifier"));
            }
            let mut rows = HashMap::with_capacity(image.entries.len());
            for (wire, stored) in &image.entries {
                let key: K = decode(wire)?;
                let (absolute, payload) = contents(stored)?;
                let value = decode(payload)?;
                let expires_at = absolute
                    .map(|time| {
                        let remaining = time.duration_since(wall).unwrap_or_default();
                        mono.checked_add(remaining)
                            .ok_or_else(|| invalid("monotonic expiry out of range"))
                    })
                    .transpose()?;
                if fresh(&key, count as usize) != id
                    && exceptions.insert(decode::<K>(wire)?, id).is_some()
                {
                    return Err(invalid("equal keys in exception buckets"));
                }
                if rows
                    .insert(
                        key,
                        Row {
                            wire_key: wire.clone(),
                            value,
                            expires_at,
                        },
                    )
                    .is_some()
                {
                    return Err(invalid("equal keys in one bucket"));
                }
            }
            lanes.push(Mutex::new(Lane { image, rows }));
        }
        for key in exceptions.keys() {
            let lane = lanes[fresh(key, count as usize)].get_mut().unwrap();
            if lane.rows.contains_key(key) {
                return Err(invalid("equal keys in home and exception buckets"));
            }
        }
        Ok(Self {
            disk,
            lanes,
            exceptions,
            sweep_cursor: AtomicUsize::new(0),
        })
    }

    fn route<Q: Hash + Eq + ?Sized>(&self, key: &Q) -> usize
    where
        K: Borrow<Q>,
    {
        self.exceptions
            .get(key)
            .copied()
            .unwrap_or_else(|| fresh(key, self.lanes.len()))
    }

    fn healthy(&self) -> io::Result<()> {
        self.disk.healthy()
    }

    fn lock(&self, id: usize) -> MutexGuard<'_, Lane<K, V>> {
        // User callbacks can unwind before staging. Hash, Eq and destructors must not panic or re-enter.
        self.lanes[id]
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn publish(&self, after: &[Bucket]) -> io::Result<()> {
        self.disk.publish(after)
    }

    pub fn read<Q: Eq + Hash + ?Sized, R>(
        &self,
        key: &Q,
        f: impl FnOnce(Option<&V>) -> R,
    ) -> io::Result<R>
    where
        K: Borrow<Q>,
    {
        let lane = self.lock(self.route(key));
        self.healthy()?;
        Ok(f(lane
            .rows
            .get(key)
            .filter(|row| row.live(Instant::now()))
            .map(|row| &row.value)))
    }

    pub fn transaction<const N: usize, R>(
        &self,
        keys: [K; N],
        f: impl FnOnce([Option<EntryRef<'_, V>>; N]) -> ([Change<V>; N], R),
    ) -> io::Result<R> {
        self.apply(keys, f).map(|(result, _)| result)
    }

    fn apply<const N: usize, R>(
        &self,
        keys: [K; N],
        f: impl FnOnce([Option<EntryRef<'_, V>>; N]) -> ([Change<V>; N], R),
    ) -> io::Result<(R, [Option<V>; N])> {
        self.healthy()?;
        for i in 0..N {
            if keys[..i].contains(&keys[i]) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "transaction keys must be distinct",
                ));
            }
        }
        let routes = keys.each_ref().map(|key| self.route(key));
        let mut ids = routes.to_vec();
        ids.sort_unstable();
        ids.dedup();
        let positions = routes.map(|id| ids.binary_search(&id).unwrap());
        let mut lanes: Vec<_> = ids.iter().map(|&id| self.lock(id)).collect();
        self.healthy()?;
        let observed = Instant::now();
        let live: [bool; N] = std::array::from_fn(|i| {
            lanes[positions[i]]
                .rows
                .get(&keys[i])
                .is_some_and(|row| row.live(observed))
        });
        let view = std::array::from_fn(|i| {
            lanes[positions[i]]
                .rows
                .get(&keys[i])
                .filter(|_| live[i])
                .map(|row| EntryRef {
                    value: &row.value,
                    expires_at: row.expires_at,
                })
        });
        let (changes, result) = f(view);
        let wall = SystemTime::now();
        let mono = Instant::now();
        let mut after = BTreeMap::new();
        let mut wire_keys: [Option<Vec<u8>>; N] = std::array::from_fn(|_| None);
        for i in 0..N {
            let change = &changes[i];
            if matches!(change, Change::Keep) {
                continue;
            }
            let p = positions[i];
            let lane = &lanes[p];
            let current = lane.rows.get(&keys[i]);
            let wire = match current {
                Some(row) => row.wire_key.clone(),
                None => postcard::to_stdvec(&keys[i]).map_err(codec)?,
            };
            let image = match after.entry(p) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(next_image(&lane.image)?)
                }
            };
            if current.is_none() && image.entries.contains_key(&wire) {
                return Err(invalid("ambiguous native key encoding"));
            }
            match change {
                Change::Put { value, expires_at } if expires_at.is_none_or(|t| t > mono) => {
                    let payload = postcard::to_stdvec(value).map_err(codec)?;
                    image
                        .entries
                        .insert(wire.clone(), cell(&payload, *expires_at, wall, mono)?);
                    wire_keys[i] = Some(wire);
                }
                _ => {
                    image.entries.remove(&wire);
                }
            }
        }
        let mut previous = std::array::from_fn(|_| None);
        if after.is_empty() {
            self.healthy()?;
            return Ok((result, previous));
        }
        let images: Vec<_> = after.into_values().collect();
        self.publish(&images)?;
        for image in images {
            let p = ids.binary_search(&(image.id as usize)).unwrap();
            lanes[p].image = image;
        }
        let mut retired_values = Vec::new();
        let mut retired_keys = Vec::new();
        for (i, (key, change)) in keys.into_iter().zip(changes).enumerate() {
            let rows = &mut lanes[positions[i]].rows;
            let old = match change {
                Change::Keep => {
                    retired_keys.push(key);
                    continue;
                }
                Change::Put { value, expires_at } if wire_keys[i].is_some() => {
                    if let Some(row) = rows.get_mut(&key) {
                        row.expires_at = expires_at;
                        retired_keys.push(key);
                        Some(std::mem::replace(&mut row.value, value))
                    } else {
                        rows.insert(
                            key,
                            Row {
                                wire_key: wire_keys[i].take().unwrap(),
                                value,
                                expires_at,
                            },
                        );
                        None
                    }
                }
                other => {
                    if let Change::Put { value, .. } = other {
                        retired_values.push(value);
                    }
                    let old = rows.remove_entry(&key).map(|(stored, row)| {
                        retired_keys.push(stored);
                        row.value
                    });
                    retired_keys.push(key);
                    old
                }
            };
            if live[i] {
                previous[i] = old;
            } else if let Some(value) = old {
                retired_values.push(value);
            }
        }
        drop(lanes);
        self.healthy()?;
        Ok((result, previous))
    }

    pub fn insert(&self, key: K, value: V) -> io::Result<Option<V>> {
        self.apply([key], |_| ([Change::set(value)], ()))
            .map(|(_, [old])| old)
    }

    pub fn insert_until(&self, key: K, value: V, deadline: Instant) -> io::Result<Option<V>> {
        self.apply([key], |_| ([Change::until(value, deadline)], ()))
            .map(|(_, [old])| old)
    }

    pub fn remove(&self, key: K) -> io::Result<Option<V>> {
        self.apply([key], |_| ([Change::Delete], ()))
            .map(|(_, [old])| old)
    }

    pub fn update<R>(
        &self,
        key: K,
        f: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
    ) -> io::Result<R> {
        self.transaction([key], |[row]| {
            let (change, result) = f(row);
            ([change], result)
        })
    }

    pub fn insert_if_absent(
        &self,
        key: K,
        value: V,
        expires_at: Option<Instant>,
    ) -> io::Result<bool> {
        self.update(key, |row| {
            if row.is_some() {
                (Change::Keep, Some(value))
            } else {
                (Change::Put { value, expires_at }, None)
            }
        })
        .map(|unused| unused.is_none())
    }

    pub fn set_expiration<Q: Eq + Hash + ?Sized>(
        &self,
        key: &Q,
        expires_at: Option<Instant>,
    ) -> io::Result<bool>
    where
        K: Borrow<Q>,
    {
        let mut lane = self.lock(self.route(key));
        self.healthy()?;
        let wall = SystemTime::now();
        let mono = Instant::now();
        let Some(row) = lane.rows.get(key).filter(|r| r.live(mono)) else {
            return Ok(false);
        };
        let mut after = next_image(&lane.image)?;
        let deletion = expires_at.is_some_and(|t| t <= mono);
        if deletion {
            after.entries.remove(&row.wire_key);
        } else {
            let bytes = postcard::to_stdvec(&row.value).map_err(codec)?;
            after
                .entries
                .insert(row.wire_key.clone(), cell(&bytes, expires_at, wall, mono)?);
        }
        self.publish(std::slice::from_ref(&after))?;
        lane.image = after;
        let retired = if deletion {
            lane.rows.remove_entry(key)
        } else {
            lane.rows.get_mut(key).unwrap().expires_at = expires_at;
            None
        };
        drop(lane);
        drop(retired);
        self.healthy()?;
        Ok(true)
    }

    /// Visits at most `budget` buckets and publishes only buckets with expired resident keys.
    pub fn sweep(&self, budget: usize) -> io::Result<usize> {
        self.healthy()?;
        let mut removed = 0;
        for _ in 0..budget.min(self.lanes.len()) {
            let id = self.sweep_cursor.fetch_add(1, Ordering::Relaxed) % self.lanes.len();
            let mut lane = self.lock(id);
            self.healthy()?;
            let now = Instant::now();
            let mut due = lane.rows.values().filter(|row| !row.live(now)).peekable();
            if due.peek().is_none() {
                continue;
            }
            let mut after = next_image(&lane.image)?;
            for row in due {
                after.entries.remove(&row.wire_key);
            }
            self.publish(std::slice::from_ref(&after))?;
            lane.image = after;
            let retired: Vec<_> = lane.rows.extract_if(|_, row| !row.live(now)).collect();
            drop(lane);
            removed += retired.len();
        }
        self.healthy()?;
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serializer};
    use std::env;
    use std::fs;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::{Arc, mpsc};
    use std::thread;

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            Self(env::temp_dir().join(format!(
                "nazo-native-{}-{}",
                std::process::id(),
                COUNT.fetch_add(1, Ordering::Relaxed)
            )))
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    // Equal keys may serialize differently. Hash remains stable for each live
    // store but its byte stream is permitted to depend on the current process.
    #[derive(Debug, Serialize, Deserialize)]
    struct Fold(String);
    impl PartialEq for Fold {
        fn eq(&self, other: &Self) -> bool {
            self.0.eq_ignore_ascii_case(&other.0)
        }
    }
    impl Eq for Fold {}
    impl Hash for Fold {
        fn hash<H: Hasher>(&self, state: &mut H) {
            let salt: u8 = env::var("NZHEAD_TEST_SALT")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            salt.hash(state);
            self.0.to_ascii_lowercase().hash(state);
        }
    }

    #[test]
    #[ignore = "invoked by equal_alias_and_changed_hash_survive_reopen"]
    fn salted_hash_child() {
        let Some(path) = env::var_os("NZHEAD_ROUTE_DIR") else {
            return;
        };
        let op = env::var("NZHEAD_ROUTE_OP").unwrap();
        let upper = || Fold("A".into());
        let lower = || Fold("a".into());
        assert_ne!(
            postcard::to_stdvec(&upper()).unwrap(),
            postcard::to_stdvec(&lower()).unwrap()
        );
        let path = Path::new(&path);
        if op == "write" {
            let s = Native::<Fold, u64>::create(path, 8, 193).unwrap();
            s.insert(upper(), 41).unwrap();
            return;
        }
        let s = Native::<Fold, u64>::open(path, 8, 193).unwrap();
        assert!(s.exceptions.contains_key(&upper()));
        assert_eq!(s.read(&lower(), |v| v.copied()).unwrap(), Some(41));
        let d = s.transaction([upper(), lower()], |_| -> ([_; 2], ()) {
            panic!("duplicate callback")
        });
        assert_eq!(d.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(s.insert(lower(), 42).unwrap(), Some(41));
        let id = s.route(&lower());
        assert_eq!(
            s.lock(id).image.entries.keys().next().unwrap(),
            &postcard::to_stdvec(&upper()).unwrap()
        );
        assert_eq!(s.remove(upper()).unwrap(), Some(42));
        s.insert(lower(), 73).unwrap();
        assert_eq!(s.route(&upper()), id);
        drop(s);
        assert_eq!(
            Native::<Fold, u64>::open(path, 8, 193)
                .unwrap()
                .read(&upper(), |v| v.copied())
                .unwrap(),
            Some(73)
        );
    }

    #[test]
    fn equal_alias_and_changed_hash_survive_reopen() {
        let dir = Temp::new();
        let route = |salt: u8| {
            let mut hash = DefaultHasher::new();
            salt.hash(&mut hash);
            "a".hash(&mut hash);
            hash.finish() % 8
        };
        let second = (1..=255u8).find(|&salt| route(salt) != route(0)).unwrap();
        for (op, salt) in [("write", 0), ("recover", second)] {
            let out = Command::new(env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "native::tests::salted_hash_child",
                    "--nocapture",
                ])
                .env("NZHEAD_ROUTE_DIR", &dir.0)
                .env("NZHEAD_ROUTE_OP", op)
                .env("NZHEAD_TEST_SALT", salt.to_string())
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{} {}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
        }
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Value(u16);
    impl Serialize for Value {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            if self.0 == 99 {
                return Err(serde::ser::Error::custom("test encoding failure"));
            }
            self.0.serialize(serializer)
        }
    }

    #[test]
    fn typed_callback_and_late_encoding_error_are_atomic() {
        let dir = Temp::new();
        let s = Native::<String, Value>::create(&dir.0, 4, 103).unwrap();
        s.insert("x".into(), Value(7)).unwrap();
        let ptr = s
            .read("x", |v| std::ptr::from_ref(v.unwrap()) as usize)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3600);
        assert!(s.set_expiration("x", Some(deadline)).unwrap());
        assert_eq!(
            s.read("x", |v| std::ptr::from_ref(v.unwrap()) as usize)
                .unwrap(),
            ptr
        );
        assert!(s.set_expiration("x", None).unwrap());
        let keep = s.lock(s.route("x")).image.generation;
        s.update("x".into(), |v| {
            assert_eq!(v.unwrap().value.0, 7);
            (Change::Keep, ())
        })
        .unwrap();
        assert_eq!(s.lock(s.route("x")).image.generation, keep);
        let err = s.transaction(["x".into(), "y".into()], |_| {
            ([Change::set(Value(12)), Change::set(Value(99))], ())
        });
        assert_eq!(err.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(s.lock(s.route("x")).image.generation, keep);
        assert_eq!(s.read("x", |v| v.unwrap().0).unwrap(), 7);
        assert!(s.read("y", |v| v.is_none()).unwrap());
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                let _ = s.transaction(["x".into(), "y".into()], |_| -> ([_; 2], ()) {
                    panic!("staging aborted")
                });
            }))
            .is_err()
        );
        assert!(s.insert_if_absent("y".into(), Value(18), None).unwrap());
        assert!(!s.insert_if_absent("x".into(), Value(99), None).unwrap());
        drop(s);
        let s = Native::<String, Value>::open(&dir.0, 4, 103).unwrap();
        assert_eq!(s.remove("x".into()).unwrap(), Some(Value(7)));
        assert_eq!(s.remove("y".into()).unwrap(), Some(Value(18)));
    }

    #[test]
    fn changing_live_ttl_serializes_the_retained_value() {
        let dir = Temp::new();
        let s = Native::<String, std::cell::Cell<u32>>::create(&dir.0, 2, 31).unwrap();
        s.insert("x".into(), std::cell::Cell::new(1)).unwrap();
        s.read("x", |v| v.unwrap().set(44)).unwrap();
        s.set_expiration("x", Some(Instant::now() + Duration::from_secs(600)))
            .unwrap();
        drop(s);
        let s = Native::<String, std::cell::Cell<u32>>::open(&dir.0, 2, 31).unwrap();
        assert_eq!(s.read("x", |v| v.unwrap().get()).unwrap(), 44);
    }

    #[test]
    fn ttl_cancel_expiry_reopen_sweep_and_no_resurrection() {
        let dir = Temp::new();
        let s = Native::<String, u64>::create(&dir.0, 2, 9).unwrap();
        let future = Instant::now() + Duration::from_secs(7200) + Duration::from_nanos(137);
        s.insert_until("x".into(), 4, future).unwrap();
        s.insert("z".into(), 33).unwrap();
        assert!(s.set_expiration("z", Some(future)).unwrap());
        assert!(s.set_expiration("z", None).unwrap());
        let id = s.route("x");
        let expected = s.lock(id).image.entries[&postcard::to_stdvec("x").unwrap()].clone();
        assert!(contents(&expected).unwrap().0.is_some());
        drop(s);
        let s = Native::<String, u64>::open(&dir.0, 2, 9).unwrap();
        assert_eq!(
            s.lock(id).image.entries[&postcard::to_stdvec("x").unwrap()],
            expected
        );
        s.transaction(["x".into(), "z".into()], |[x, z]| {
            assert!(x.unwrap().expires_at.unwrap() > Instant::now());
            assert!(z.unwrap().expires_at.is_none());
            ([Change::Keep, Change::Keep], ())
        })
        .unwrap();
        assert!(s.set_expiration("x", Some(Instant::now())).unwrap());
        assert!(!s.set_expiration("x", None).unwrap());
        drop(s);
        let (disk, imgs) = Disk::open(&dir.0, 2, 9).unwrap();
        let zid = fresh("z", 2);
        let mut image = next_image(&imgs[zid]).unwrap();
        let bytes = postcard::to_stdvec(&33u64).unwrap();
        image.entries.insert(
            postcard::to_stdvec("z").unwrap(),
            Cell {
                expiry: Some(10),
                value: [999_999_999u32.to_le_bytes().as_slice(), bytes.as_slice()].concat(),
            },
        );
        disk.publish(&[image]).unwrap();
        drop(disk);
        let s = Native::<String, u64>::open(&dir.0, 2, 9).unwrap();
        assert!(s.read("z", |v| v.is_none()).unwrap());
        assert!(!s.set_expiration("z", None).unwrap());
        assert_eq!(s.sweep(2).unwrap(), 1);
        assert_eq!(s.sweep(2).unwrap(), 0);
        drop(s);
        let s = Native::<String, u64>::open(&dir.0, 2, 9).unwrap();
        assert!(s.read("x", |v| v.is_none()).unwrap() && s.read("z", |v| v.is_none()).unwrap());
    }

    #[test]
    fn rejects_aliases_bad_native_bytes_and_out_of_range_expiry() {
        for variant in 0..5 {
            let dir = Temp::new();
            let (disk, mut images) = Disk::create(&dir.0, 2, 88).unwrap();
            let good = Cell {
                value: vec![7],
                expiry: None,
            };
            let (upper, lower) = (
                postcard::to_stdvec(&Fold("A".into())).unwrap(),
                postcard::to_stdvec(&Fold("a".into())).unwrap(),
            );
            for img in &mut images {
                img.generation = 1;
            }
            images[0].entries.insert(upper, good.clone());
            match variant {
                0 => {
                    images[1].entries.insert(lower, good);
                }
                1 => {
                    images[0].entries.insert(lower, good);
                }
                2 => {
                    images[0].entries.insert(vec![255], good);
                }
                3 => {
                    images[0].entries.insert(
                        lower,
                        Cell {
                            value: vec![7, 0],
                            expiry: None,
                        },
                    );
                }
                _ => {
                    images[0].entries.insert(
                        lower,
                        Cell {
                            value: [u32::MAX.to_le_bytes().as_slice(), &[7]].concat(),
                            expiry: Some(6),
                        },
                    );
                }
            }
            disk.publish(&images).unwrap();
            drop(disk);
            assert_eq!(
                Native::<Fold, u8>::open(&dir.0, 2, 88)
                    .err()
                    .unwrap()
                    .kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn overflow_before_write_and_uncertain_io_poison() {
        let dir = Temp::new();
        let (disk, mut images) = Disk::create(&dir.0, 1, 3).unwrap();
        images[0].generation = u64::MAX;
        disk.publish(&images).unwrap();
        drop(disk);
        let s = Native::<u64, u64>::open(&dir.0, 1, 3).unwrap();
        assert!(s.insert(1, 8).is_err());
        assert!(s.read(&1, |v| v.is_none()).unwrap());
        assert!(!dir.0.join("work-0").exists());
        let dir = Temp::new();
        let s = Native::<u64, u64>::create(&dir.0, 1, 3).unwrap();
        fs::write(dir.0.join("work-0"), b"leftover").unwrap();
        assert!(s.insert(1, 9).is_err());
        assert!(s.read(&1, |_| panic!("poisoned read")).is_err());
        assert!(
            s.update(2, |_| -> (Change<u64>, ()) { panic!("poisoned callback") })
                .is_err()
        );
        assert!(s.sweep(0).is_err());
    }

    #[test]
    fn disjoint_callbacks_progress_and_overlapping_updates_serialize() {
        let dir = Temp::new();
        let s = Arc::new(Native::<u64, u64>::create(&dir.0, 4, 5).unwrap());
        let left = 0;
        let right = (1..).find(|k| s.route(k) != s.route(&left)).unwrap();
        let (entered, seen) = mpsc::channel();
        let mut handles = Vec::new();
        let mut release = Vec::new();
        for key in [left, right] {
            let s = s.clone();
            let entered = entered.clone();
            let (tx, rx) = mpsc::channel();
            release.push(tx);
            handles.push(thread::spawn(move || {
                s.update(key, |_| {
                    entered.send(()).unwrap();
                    rx.recv_timeout(Duration::from_secs(5)).unwrap();
                    (Change::set(10), ())
                })
                .unwrap();
            }));
        }
        for _ in 0..2 {
            seen.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        for tx in release {
            tx.send(()).unwrap();
        }
        for h in handles {
            h.join().unwrap();
        }
        thread::scope(|scope| {
            for order in [[left, right], [right, left]] {
                let s = &s;
                scope.spawn(move || {
                    for _ in 0..5 {
                        s.transaction(order, |[a, b]| {
                            (
                                [
                                    Change::set(a.unwrap().value + 1),
                                    Change::set(b.unwrap().value + 1),
                                ],
                                (),
                            )
                        })
                        .unwrap();
                    }
                });
            }
        });
        assert_eq!(s.read(&left, |v| v.copied()).unwrap(), Some(20));
        assert_eq!(s.read(&right, |v| v.copied()).unwrap(), Some(20));
    }
}

include!("reclaim.rs");
