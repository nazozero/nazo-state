//! Single-owner contract fixture. Only offsets and deadlines are resident.
//! Append payloads first, then publish one replacement index for the batch.
//! Unpublished tails are harmless. No compaction or power-loss guarantee.
use nazo_state::{Change, EntryRef, OwnedBytes, TypedBackend, native::NativeBackend};
use parking_lot::Mutex;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

type Index = BTreeMap<Vec<u8>, (u64, usize, Option<SystemTime>)>;
type Row<'a> = Option<EntryRef<'a, [u8]>>;

pub struct Disk {
    index: PathBuf,
    state: Mutex<(File, Index)>,
    wall: SystemTime,
    origin: Instant,
}

impl Disk {
    pub fn open(dir: &Path) -> io::Result<Self> {
        let index = dir.join("index");
        let rows = match fs::read(&index) {
            Ok(bytes) => postcard::from_bytes(&bytes).map_err(io::Error::other)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Index::new(),
            Err(e) => return Err(e),
        };
        let data = File::options()
            .create(true)
            .append(true)
            .read(true)
            .open(dir.join("data"))?;
        Ok(Self {
            index,
            state: Mutex::new((data, rows)),
            wall: SystemTime::now(),
            origin: Instant::now(),
        })
    }

    fn edit<R, W: OwnedBytes>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&[Row<'_>]) -> (Vec<Change<W>>, R),
    ) -> io::Result<R> {
        let (file, index) = &mut *self.state.lock();
        let now = Instant::now();
        let mut values = Vec::with_capacity(keys.len());
        for &key in keys {
            let Some(&(offset, len, deadline)) = index.get(key) else {
                values.push(None);
                continue;
            };
            let at =
                deadline.map(|t| self.origin + t.duration_since(self.wall).unwrap_or_default());
            if at.is_some_and(|t| t <= now) {
                values.push(None);
                continue;
            }
            file.seek(SeekFrom::Start(offset))?;
            let mut value = vec![0; len];
            file.read_exact(&mut value)?;
            values.push(Some((value, at)));
        }
        let rows: Vec<_> = values
            .iter()
            .map(|v| {
                v.as_ref()
                    .map(|(v, at)| EntryRef::borrowed(v.as_slice(), *at))
            })
            .collect();
        let (changes, result) = run(&rows);
        if changes.iter().all(|c| matches!(c, Change::Keep)) {
            return Ok(result);
        }
        let mut next = index.clone();
        for (&key, change) in keys.iter().zip(changes) {
            match change {
                Change::Keep => {}
                Change::Delete => {
                    next.remove(key);
                }
                Change::Put { value, expires_at } => {
                    let offset = file.seek(SeekFrom::End(0))?;
                    file.write_all(value.as_ref())?;
                    let deadline =
                        expires_at.map(|t| self.wall + t.saturating_duration_since(self.origin));
                    next.insert(key.to_vec(), (offset, value.as_ref().len(), deadline));
                }
            }
        }
        let tmp = self.index.with_extension("tmp");
        fs::write(&tmp, postcard::to_stdvec(&next).map_err(io::Error::other)?)?;
        fs::rename(tmp, &self.index)?;
        *index = next;
        Ok(result)
    }
}

impl NativeBackend for Disk {
    fn native_read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.native_read_many(&[key], |v| f(v[0]))
    }
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.edit::<_, Vec<u8>>(keys, |rows| {
            let values: Vec<_> = rows.iter().map(|r| r.map(|r| r.value)).collect();
            (vec![], f(&values))
        })
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        let keys: Vec<_> = pairs.iter().map(|p| p.0).collect();
        self.edit(&keys, |_| {
            (
                pairs.iter().map(|p| Change::set(p.1.to_vec())).collect(),
                (),
            )
        })
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.native_entry(key, |r| {
            r.map(|r| {
                r.expires_at
                    .map(|t| t.saturating_duration_since(Instant::now()))
            })
        })
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.native_expire_if(key, at, |_| Ok(true))
    }
    fn native_update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Row<'_>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.update_bytes(key, f)
    }
}

impl TypedBackend for Disk {
    fn read_bytes<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.native_read(key, f)
    }
    fn read_many_bytes<R>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.native_read_many(keys, f)
    }
    fn put_bytes(&self, key: &[u8], value: &[u8]) -> io::Result<()> {
        self.native_put_many(&[(key, value)])
    }
    fn contains_bytes(&self, key: &[u8]) -> io::Result<bool> {
        self.native_read(key, |r| r.is_some())
    }
    fn delete_bytes(&self, key: &[u8]) -> io::Result<bool> {
        self.native_update(key, |r| (Change::Delete, r.is_some()))
    }
    fn ttl_bytes(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.native_ttl(key)
    }
    fn expire_bytes(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.native_expire(key, at)
    }
    fn update_field_bytes<const N: usize>(
        &self,
        key: &[u8],
        offset: usize,
        edit: impl FnOnce(&mut [u8; N]) -> io::Result<()>,
    ) -> io::Result<bool> {
        self.native_update(key, |entry| {
            let Some(row) = entry else {
                return (Change::Keep, Ok(false));
            };
            let mut value = row.value.to_vec();
            let result = value
                .get_mut(offset..)
                .and_then(|v| v.first_chunk_mut())
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))
                .and_then(edit);
            match result {
                Ok(()) => (
                    Change::Put {
                        value,
                        expires_at: row.expires_at,
                    },
                    Ok(true),
                ),
                Err(e) => (Change::Keep, Err(e)),
            }
        })?
    }
    fn update_bytes<R, W: OwnedBytes>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Row<'_>) -> (Change<W>, R),
    ) -> io::Result<R> {
        self.edit(&[key], |rows| {
            let (c, r) = edit(rows[0]);
            (vec![c], r)
        })
    }
    fn transaction_bytes<const N: usize, R, W: OwnedBytes>(
        &self,
        keys: [&[u8]; N],
        edit: impl FnOnce([Row<'_>; N]) -> ([Change<W>; N], R),
    ) -> io::Result<R> {
        if keys.iter().enumerate().any(|(i, k)| keys[..i].contains(k)) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.edit(&keys, |rows| {
            let (c, r) = edit(rows.try_into().unwrap());
            (c.into(), r)
        })
    }
}
