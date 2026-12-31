//! A resident extent index with optional caching of selected payloads. Replay and
//! publication interpret the same records at the same absolute offsets.
use super::super::{Operation, WireStamp, byte_recovery, invalid, recovered_deadline};
#[cfg(feature = "key-watch")]
use super::watch::WatchSet;
use super::{
    Clock, FRAME_HEADER_LEN,
    cache::{Cache, SHARED_READ},
    rows::Rows,
};
use crate::{EntryRef, KeyMemory, journal, native::ESC};
use smallvec::SmallVec;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

impl<'a, V: ?Sized> EntryRef<'a, V> {
    /// Borrow a value without resident allocation, access or eviction metadata.
    pub fn borrowed(value: &'a V, expires_at: Option<Instant>) -> Self {
        Self {
            value,
            expires_at,
            allocated_bytes: 0,
            no_evict: false,
            access_word: 0,
            access: None,
        }
    }
}

pub(super) type Row<'a> = Option<EntryRef<'a, [u8]>>;
type Loaded = (Snapshot<0>, Option<Instant>);

#[derive(Default)]
pub(super) struct Snapshot<const INLINE: usize> {
    bytes: SmallVec<[u8; INLINE]>,
    shared: Option<Arc<[u8]>>,
}

impl<const INLINE: usize> Snapshot<INLINE> {
    pub(super) fn as_slice(&self) -> &[u8] {
        self.shared.as_deref().unwrap_or(&self.bytes)
    }
}

pub(super) struct Index {
    pub(super) file: File,
    pub(super) rows: Rows,
    cache: Cache,
    sweep_cursor: usize,
    #[cfg(feature = "key-watch")]
    pub(super) watches: parking_lot::Mutex<WatchSet>,
}

#[derive(Clone)]
pub(super) struct Position {
    pub(super) offset: u64,
    pub(super) len: usize,
    crc: u32,
    // Only the native type tag, so memory probes never load cold values.
    pub(super) tag: u8,
    pub(super) deadline: Option<Instant>,
}

impl super::DiskStore {
    /// Estimate resident bytes for a live key, excluding unused table capacity
    /// and file-system pages. Reading this metadata never warms the cache.
    pub fn key_memory(&self, key: &[u8]) -> io::Result<Option<KeyMemory>> {
        self.read(|index| {
            Ok(index.live(key, Instant::now()).map(|pos| {
                let cached = index.cache.key_bytes(pos.offset);
                KeyMemory {
                    allocated_bytes: size_of::<(Box<[u8]>, Position)>() + 1 + key.len() + cached,
                    idle_seconds: 0,
                    frequency: 0,
                    no_evict: false,
                    expires_at: pos.deadline,
                    value_type: crate::native::value_type(&pos.type_header()).unwrap_or("string"),
                    encoding: "disk",
                }
            }))
        })
    }
}

impl Position {
    pub(super) fn type_header(&self) -> [u8; 2] {
        [ESC, self.tag]
    }

    pub(super) fn live(&self, now: Instant) -> bool {
        self.deadline.is_none_or(|t| t > now)
    }

    pub(super) fn read(&self, file: &File, bytes: &mut [u8]) -> io::Result<()> {
        #[cfg(unix)]
        std::os::unix::fs::FileExt::read_exact_at(file, bytes, self.offset)?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileExt;
            let mut done = 0;
            while done < bytes.len() {
                let n = file.seek_read(&mut bytes[done..], self.offset + done as u64)?;
                if n == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                done += n;
            }
        }
        if crc32fast::hash(bytes) != self.crc {
            return Err(invalid("disk value checksum mismatch"));
        }
        Ok(())
    }

    pub(super) fn load(&self, file: &File) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; self.len];
        self.read(file, &mut bytes)?;
        Ok(bytes)
    }
}

impl Clock {
    fn deadline(self, stamp: WireStamp) -> io::Result<Instant> {
        Ok(recovered_deadline(stamp, self.wall, self.mono)?.unwrap_or(self.mono))
    }
}

impl Index {
    pub(super) fn new(path: &Path, cache_bytes: usize) -> io::Result<Self> {
        Ok(Self {
            file: File::open(path)?,
            rows: Rows::default(),
            sweep_cursor: 0,
            #[cfg(feature = "key-watch")]
            watches: Default::default(),
            cache: Cache::new(cache_bytes),
        })
    }

    pub(super) fn cache_limit(&self) -> usize {
        self.cache.limit
    }

    pub(super) fn cached_bytes(&self) -> usize {
        self.cache.bytes()
    }

    pub(super) fn purge_cache(&mut self) -> Cache {
        let empty = Cache::new(self.cache.limit);
        std::mem::replace(&mut self.cache, empty)
    }

    pub(super) fn cache_usage(&self) -> (usize, usize) {
        self.cache.usage()
    }

    pub(super) fn recover(&mut self, file: &mut File) -> io::Result<()> {
        let length = file.metadata()?.len();
        let mut magic = [0; super::MAGIC.len()];
        file.read_exact(&mut magic)?;
        if &magic != super::MAGIC {
            return Err(invalid("not a disk store"));
        }
        let clock = Clock::now();
        if let Some(end) = self.replay(file, magic.len() as u64, length, |_, stamp| {
            clock.deadline(stamp)
        })? {
            file.set_len(end)?;
        }
        self.rows.retain(|_, p| p.live(clock.mono));
        Ok(())
    }

    pub(super) fn replay(
        &mut self,
        file: &mut File,
        start: u64,
        length: u64,
        deadline: impl Fn(&[u8], WireStamp) -> io::Result<Instant>,
    ) -> io::Result<Option<u64>> {
        let mut buf = Vec::new();
        journal::scan_frames(
            &mut io::BufReader::new(file),
            start,
            length,
            &mut |reader, n, crc, end| {
                buf.clear();
                buf.try_reserve(n).map_err(io::Error::other)?;
                buf.resize(n, 0);
                reader.read_exact(&mut buf)?;
                apply(
                    &mut self.rows,
                    None,
                    #[cfg(feature = "key-watch")]
                    None,
                    &buf,
                    crc,
                    end - n as u64,
                    &deadline,
                )
            },
        )
    }

    pub(super) fn sweep_expired(&mut self, now: Instant) {
        let rows = &mut self.rows.table;
        let size = rows.num_buckets();
        for _ in 0..size.min(128) {
            self.sweep_cursor = (self.sweep_cursor + 1) & (size - 1);
            if let Ok(entry) = rows.get_bucket_entry(self.sweep_cursor)
                && !entry.get().1.live(now)
            {
                let ((key, pos), _) = entry.remove();
                self.rows.key_bytes -= key.len();
                self.rows.value_bytes -= pos.len as u64;
                #[cfg(feature = "key-watch")]
                self.watches.get_mut().reclaim(&key);
                self.cache.delete(pos.offset);
            }
        }
    }

    pub(super) fn keep_for_compaction(&self, _key: &[u8], pos: &Position, now: Instant) -> bool {
        let live = pos.live(now);
        #[cfg(feature = "key-watch")]
        if !live {
            self.watches.lock().expire(_key, false);
        }
        live
    }

    pub(super) fn live(&self, key: &[u8], now: Instant) -> Option<&Position> {
        let pos = self.rows.get(key)?;
        if self.keep_for_compaction(key, pos, now) {
            return Some(pos);
        }
        if self.cache.admits(pos.len) {
            self.cache.expire(pos.offset);
        }
        None
    }

    fn snapshot<const N: usize>(&self, pos: &Position, out: &mut Snapshot<N>) -> io::Result<()> {
        if pos.len >= SHARED_READ || self.cache.admits(pos.len) {
            out.shared = Some(
                self.cache
                    .read(pos.offset, pos.len, |b| pos.read(&self.file, b))?,
            );
            return Ok(());
        }
        out.shared = None;
        out.bytes.reserve_exact(pos.len);
        out.bytes.resize(pos.len, 0);
        pos.read(&self.file, &mut out.bytes)
    }

    pub(super) fn entry<'a>(
        &self,
        key: &[u8],
        now: Instant,
        bytes: &'a mut Snapshot<256>,
    ) -> io::Result<Row<'a>> {
        let Some(pos) = self.live(key, now) else {
            return Ok(None);
        };
        self.snapshot(pos, bytes)?;
        Ok(Some(EntryRef::borrowed(bytes.as_slice(), pos.deadline)))
    }

    // A staged transaction owns its expiry decision. Observation cannot fire a
    // WATCH callback, even when the caller later rejects the proposed edits.
    pub(super) fn observed(&self, key: &[u8], now: Instant) -> Option<&Position> {
        self.rows.get(key).filter(|pos| pos.live(now))
    }

    pub(super) fn expired(&self, key: &[u8], now: Instant) -> bool {
        let due = self.rows.get(key).is_some_and(|pos| !pos.live(now));
        #[cfg(feature = "key-watch")]
        if due && self.watches.lock().was_expired(key) {
            return false;
        }
        due
    }

    pub(super) fn observed_many(
        &self,
        keys: &[&[u8]],
        now: Instant,
    ) -> io::Result<Vec<Option<Loaded>>> {
        self.snapshots(keys.iter().map(|key| self.observed(key, now)))
    }

    pub(super) fn many(&self, keys: &[&[u8]], now: Instant) -> io::Result<Vec<Option<Loaded>>> {
        self.snapshots(keys.iter().map(|key| self.live(key, now)))
    }

    fn snapshots<'a>(
        &self,
        positions: impl Iterator<Item = Option<&'a Position>>,
    ) -> io::Result<Vec<Option<Loaded>>> {
        positions
            .map(|pos| {
                pos.map(|pos| {
                    let mut bytes = Snapshot::default();
                    self.snapshot(pos, &mut bytes)?;
                    Ok((bytes, pos.deadline))
                })
                .transpose()
            })
            .collect()
    }

    pub(super) fn apply(
        &mut self,
        frame: &[u8],
        start: u64,
        clock: Clock,
        _notify: bool,
    ) -> io::Result<()> {
        let (header, payload) = frame.split_first_chunk::<FRAME_HEADER_LEN>().unwrap();
        let (_, checksum) = journal::parse_frame_header(header)?;
        apply(
            &mut self.rows,
            (self.cache.limit != 0).then_some((&mut self.cache, clock.mono)),
            #[cfg(feature = "key-watch")]
            _notify.then(|| self.watches.get_mut()),
            payload,
            checksum,
            start + FRAME_HEADER_LEN as u64,
            |_, stamp| clock.deadline(stamp),
        )
    }
}

fn apply(
    rows: &mut Rows,
    mut cache: Option<(&mut Cache, Instant)>,
    #[cfg(feature = "key-watch")] mut watches: Option<&mut WatchSet>,
    payload: &[u8],
    crc: u32,
    start: u64,
    deadline: impl Fn(&[u8], WireStamp) -> io::Result<Instant>,
) -> io::Result<()> {
    byte_recovery::visit_encoded(payload, crc, |op, _| {
        // Retain even a now-expired predecessor until later Renew records have
        // been seen: a renewal may have extended it before the initial deadline.
        let _key = match op {
            Operation::Put {
                key,
                value,
                no_evict: false,
                expires_at,
            } => {
                // Postcard borrows this exact slice of the validated frame.
                let offset = start + payload.subslice_range(value).unwrap().start as u64;
                let pos = Position {
                    offset,
                    len: value.len(),
                    crc: crc32fast::hash(value),
                    tag: match value {
                        [ESC, tag, ..] => *tag,
                        [ESC] => 0, // A truncated native header is not a string.
                        _ => ESC,
                    },
                    deadline: expires_at.map(|t| deadline(key, t)).transpose()?,
                };
                if let Some(old) = rows.get_mut(key) {
                    // Transfer heat only from a live predecessor. Blind writes
                    // to cold or expired keys must not displace demand reads.
                    if let Some((cache, now)) = cache.as_mut()
                        && cache.delete(old.offset)
                        && old.live(*now)
                        && pos.live(*now)
                    {
                        cache.refresh(offset, value);
                    }
                    let new_len = pos.len as u64;
                    let old_len = std::mem::replace(old, pos).len as u64;
                    rows.value_bytes = rows.value_bytes - old_len + new_len;
                } else {
                    rows.insert(key.into(), pos);
                }
                key
            }
            Operation::Delete { key } => {
                if let Some(old) = rows.remove(key)
                    && let Some((cache, _)) = cache.as_mut()
                {
                    cache.delete(old.offset);
                }
                key
            }
            Operation::Renew {
                key,
                value_len,
                no_evict: false,
                expires_at,
            } => {
                let old = rows
                    .get_mut(key)
                    .filter(|p| p.len == value_len)
                    .ok_or_else(|| invalid("missing disk renewal predecessor"))?;
                old.deadline = expires_at.map(|t| deadline(key, t)).transpose()?;
                key
            }
            _ => return Err(invalid("unsupported disk record")),
        };
        #[cfg(feature = "key-watch")]
        if let Some(watches) = watches.as_deref_mut() {
            watches.publish(_key, crate::KeyPublication::Write);
        }
        Ok(())
    })
}
