use hashbrown::HashTable;
use parking_lot::RwLock;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

type Key = [u8; 16];
type Val = Vec<u8>;
const FAR: u64 = 1 << 63;
const ORIGIN: u64 = 1 << 62;

fn nanos(origin: Instant, time: Instant) -> (bool, u128) {
    match time.checked_duration_since(origin) {
        Some(span) => (true, span.as_nanos()),
        None => (false, origin.duration_since(time).as_nanos()),
    }
}

#[inline]
fn pair(origin: Instant, deadline: Instant) -> (Option<u64>, u64) {
    let (later, ns) = nanos(origin, deadline);
    if later {
        let code = (ns < u128::from(FAR - ORIGIN)).then(|| ORIGIN + ns as u64);
        (code, ns.min(u128::from(u64::MAX - 1)) as u64)
    } else {
        let code = (ns < u128::from(ORIGIN)).then(|| ORIGIN - ns as u64);
        (code, 0)
    }
}

pub trait Deadline {
    type Field: Copy + Default;
    type Side: Default;
    fn clear(side: &mut Self::Side, field: Self::Field);
    fn put(
        side: &mut Self::Side,
        field: &mut Self::Field,
        time: Option<Instant>,
        origin: Instant,
    ) -> u64;
    fn live(side: &Self::Side, field: Self::Field, origin: Instant) -> bool;
    fn decode(side: &Self::Side, field: Self::Field, origin: Instant) -> Option<Instant>;
    fn extras(side: &Self::Side) -> (usize, usize);
}
pub enum Absolute {}
impl Deadline for Absolute {
    type Field = Option<Instant>;
    type Side = ();
    fn clear(_: &mut (), _: Option<Instant>) {}
    #[inline]
    fn put(_: &mut (), field: &mut Option<Instant>, time: Option<Instant>, origin: Instant) -> u64 {
        *field = time;
        time.map_or(u64::MAX, |d| {
            d.checked_duration_since(origin)
                .unwrap_or_default()
                .as_nanos()
                .min(u128::from(u64::MAX - 1)) as u64
        })
    }
    #[inline]
    fn live(_: &(), field: Option<Instant>, _: Instant) -> bool {
        field.is_none_or(|d| Instant::now() < d)
    }
    fn decode(_: &(), field: Option<Instant>, _: Instant) -> Option<Instant> {
        field
    }
    fn extras(_: &()) -> (usize, usize) {
        (0, 0)
    }
}
pub enum Packed {}
impl Deadline for Packed {
    type Field = u64;
    type Side = Vec<Option<Instant>>;
    #[inline]
    fn clear(side: &mut Self::Side, field: u64) {
        if field >= FAR {
            side[(field - FAR) as usize] = None;
        }
    }
    #[inline]
    fn put(
        side: &mut Self::Side,
        field: &mut u64,
        deadline: Option<Instant>,
        origin: Instant,
    ) -> u64 {
        let (next, lower) = match deadline {
            None => (Some(0), u64::MAX),
            Some(d) => pair(origin, d),
        };
        *field = if let Some(next) = next {
            Self::clear(side, *field);
            next
        } else {
            let slot = if *field >= FAR {
                (*field - FAR) as usize
            } else if let Some(slot) = side.iter().position(Option::is_none) {
                slot
            } else {
                side.push(None);
                side.len() - 1
            };
            side[slot] = deadline;
            assert!((slot as u64) < FAR);
            FAR + slot as u64
        };
        lower
    }
    #[inline]
    fn live(side: &Self::Side, field: u64, origin: Instant) -> bool {
        if field == 0 {
            return true;
        }
        let now = Instant::now();
        if field >= FAR {
            return now < side[(field - FAR) as usize].unwrap();
        }
        match pair(origin, now).0 {
            Some(encoded) => encoded < field,
            None => now < origin,
        }
    }
    fn decode(side: &Self::Side, field: u64, origin: Instant) -> Option<Instant> {
        match field {
            0 => None,
            _ if field >= FAR => side[(field - FAR) as usize],
            _ if field >= ORIGIN => Some(
                origin
                    .checked_add(Duration::from_nanos(field - ORIGIN))
                    .unwrap(),
            ),
            _ => Some(
                origin
                    .checked_sub(Duration::from_nanos(ORIGIN - field))
                    .unwrap(),
            ),
        }
    }
    fn extras(side: &Self::Side) -> (usize, usize) {
        (
            side.iter().flatten().count(),
            side.capacity() * size_of::<Option<Instant>>(),
        )
    }
}
struct Record<D: Deadline> {
    hash: u64,
    key: Key,
    value: Val,
    deadline: D::Field,
}
struct Table<D: Deadline> {
    entries: HashTable<Record<D>>,
    side: D::Side,
}
#[repr(align(128))]
struct Shard<D: Deadline>(RwLock<Table<D>>, AtomicU64);
#[inline]
fn note_min(bound: &AtomicU64, value: u64) {
    if value < bound.load(Ordering::Relaxed) {
        bound.store(value, Ordering::Release);
    }
}

/// A Memory-only public-path probe. Storage, safe hash, sharding and guards
/// follow the frozen store. There is no batch, checkpoint or persistence layer.
pub struct Study<D: Deadline> {
    shards: Box<[Shard<D>]>,
    hash: RandomState,
    origin: Instant,
}
impl<D: Deadline> Study<D> {
    pub fn new(keys: usize, shards: usize) -> Self {
        Self {
            shards: (0..shards)
                .map(|_| {
                    Shard(
                        RwLock::new(Table {
                            entries: HashTable::with_capacity(keys.div_ceil(shards)),
                            side: D::Side::default(),
                        }),
                        AtomicU64::new(u64::MAX),
                    )
                })
                .collect(),
            hash: RandomState::new(),
            origin: Instant::now(),
        }
    }
    #[inline]
    fn locate(&self, key: &Key) -> (&Shard<D>, u64) {
        let hash = self.hash.hash_one(key);
        (
            &self.shards[(hash >> 32) as usize & (self.shards.len() - 1)],
            hash,
        )
    }
    #[inline]
    pub fn read<R>(&self, key: &Key, f: impl FnOnce(Option<&Val>) -> R) -> R {
        let (shard, hash) = self.locate(key);
        let g = shard.0.read();
        f(g.entries
            .find(hash, |r| &r.key == key)
            .filter(|r| D::live(&g.side, r.deadline, self.origin))
            .map(|r| &r.value))
    }
    pub fn insert(&self, key: Key, value: Val, deadline: Option<Instant>) {
        let (shard, hash) = self.locate(&key);
        let mut g = shard.0.write();
        let Table { entries, side } = &mut *g;
        let spare = if let Some(row) = entries.find_mut(hash, |r| r.key == key) {
            let tick = D::put(side, &mut row.deadline, deadline, self.origin);
            note_min(&shard.1, tick);
            Some(std::mem::replace(&mut row.value, value))
        } else {
            let mut field = D::Field::default();
            let tick = D::put(side, &mut field, deadline, self.origin);
            note_min(&shard.1, tick);
            entries.insert_unique(
                hash,
                Record {
                    hash,
                    key,
                    value,
                    deadline: field,
                },
                |r| r.hash,
            );
            None
        };
        drop(g);
        drop(spare);
    }
    #[inline]
    pub fn set_expiration(&self, key: &Key, deadline: Option<Instant>) -> bool {
        let (shard, hash) = self.locate(key);
        let mut g = shard.0.write();
        let Table { entries, side } = &mut *g;
        let Some(row) = entries.find_mut(hash, |r| &r.key == key) else {
            return false;
        };
        if !D::live(side, row.deadline, self.origin) {
            return false;
        }
        let tick = D::put(side, &mut row.deadline, deadline, self.origin);
        note_min(&shard.1, tick);
        true
    }
    pub fn inspect(&self, key: &Key) -> Option<(usize, Option<Instant>)> {
        let (shard, hash) = self.locate(key);
        let g = shard.0.read();
        let r = g.entries.find(hash, |r| &r.key == key)?;
        D::live(&g.side, r.deadline, self.origin).then(|| {
            (
                r.value.as_ptr() as usize,
                D::decode(&g.side, r.deadline, self.origin),
            )
        })
    }
    pub fn remove(&self, key: Key) {
        let (shard, hash) = self.locate(&key);
        let mut g = shard.0.write();
        let row = if let Ok(found) = g.entries.find_entry(hash, |r| r.key == key) {
            let row = found.remove().0;
            D::clear(&mut g.side, row.deadline);
            Some(row)
        } else {
            None
        };
        drop(g);
        drop(row);
    }
    pub fn geometry(&self) -> [usize; 5] {
        let mut stat = [size_of::<Record<D>>(), size_of::<Shard<D>>(), 0, 0, 0];
        for shard in &self.shards {
            let g = shard.0.read();
            stat[2] += g.entries.num_buckets();
            let (live, allocated) = D::extras(&g.side);
            stat[3] += live;
            stat[4] += allocated;
        }
        stat
    }
}

pub fn roundtrip() {
    let origin = Instant::now();
    let far = Duration::from_secs(1 << 55);
    let near = Duration::from_nanos(ORIGIN);
    let mut slots = Vec::new();
    let mut enc = 0;
    let probes = [
        origin,
        origin + Duration::from_nanos(1),
        origin - Duration::from_nanos(1),
        origin + far,
        origin - far,
        origin + near,
        origin + near - Duration::from_nanos(1),
        origin + near + Duration::from_nanos(1),
        origin - near,
        origin - near - Duration::from_nanos(1),
        origin - near + Duration::from_nanos(1),
    ];
    for &offset in probes.iter().chain(probes.iter().rev()) {
        Packed::put(&mut slots, &mut enc, Some(offset), origin);
        assert_eq!(Packed::decode(&slots, enc, origin), Some(offset));
        assert!(slots.iter().flatten().count() <= 1);
    }
    Packed::put(&mut slots, &mut enc, None, origin);
    assert_eq!(Packed::decode(&slots, enc, origin), None);
    assert_eq!(slots.iter().flatten().count(), 0);
}
