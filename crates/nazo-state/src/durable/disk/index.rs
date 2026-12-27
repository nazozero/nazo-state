//! Only keys and file extents survive a read. Replay and publication interpret
//! the same borrowed Put/Delete/Renew records at the same absolute offsets.
use super::super::{Operation, byte_recovery, invalid, recovered_deadline};
use super::{Clock, FRAME_HEADER_LEN};
use crate::{EntryRef, journal};
use smallvec::SmallVec;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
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
type Loaded = (Vec<u8>, Option<Instant>);
type Rows = HashMap<Box<[u8]>, Position>;

pub(super) struct Index {
    pub(super) file: File,
    pub(super) rows: Rows,
}

pub(super) struct Position {
    offset: u64,
    pub(super) len: usize,
    crc: u32,
    pub(super) deadline: Option<Instant>,
}

impl Position {
    pub(super) fn live(&self, now: Instant) -> bool {
        self.deadline.is_none_or(|t| t > now)
    }

    fn read(&self, file: &File, bytes: &mut [u8]) -> io::Result<()> {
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

impl Index {
    pub(super) fn new(path: &Path) -> io::Result<Self> {
        Ok(Self {
            file: File::open(path)?,
            rows: Rows::default(),
        })
    }

    pub(super) fn recover(&mut self, file: &mut File) -> io::Result<()> {
        let length = file.metadata()?.len();
        let mut magic = [0; super::MAGIC.len()];
        file.read_exact(&mut magic)?;
        if &magic != super::MAGIC {
            return Err(invalid("not a disk store"));
        }
        let clock = Clock::now();
        let mut buf = Vec::new();
        let mut reader = io::BufReader::new(&mut *file);
        let tail = journal::scan_frames(
            &mut reader,
            magic.len() as u64,
            length,
            &mut |reader, n, crc, end| {
                buf.clear();
                buf.try_reserve(n).map_err(io::Error::other)?;
                buf.resize(n, 0);
                reader.read_exact(&mut buf)?;
                apply(&mut self.rows, &buf, crc, end - n as u64, clock)
            },
        )?;
        if let Some(end) = tail {
            file.set_len(end)?;
        }
        self.rows.retain(|_, p| p.live(clock.mono));
        Ok(())
    }

    pub(super) fn live(&self, key: &[u8], now: Instant) -> Option<&Position> {
        self.rows.get(key).filter(|p| p.live(now))
    }

    pub(super) fn entry<'a>(
        &self,
        key: &[u8],
        now: Instant,
        bytes: &'a mut SmallVec<[u8; 256]>,
    ) -> io::Result<Row<'a>> {
        let Some(pos) = self.live(key, now) else {
            return Ok(None);
        };
        bytes.resize(pos.len, 0);
        pos.read(&self.file, bytes)?;
        Ok(Some(EntryRef::borrowed(bytes.as_slice(), pos.deadline)))
    }

    pub(super) fn many(&self, keys: &[&[u8]], now: Instant) -> io::Result<Vec<Option<Loaded>>> {
        keys.iter()
            .map(|key| {
                self.live(key, now)
                    .map(|pos| Ok((pos.load(&self.file)?, pos.deadline)))
                    .transpose()
            })
            .collect()
    }

    pub(super) fn apply(&mut self, frame: &[u8], start: u64, clock: Clock) -> io::Result<()> {
        let (header, payload) = frame.split_first_chunk::<FRAME_HEADER_LEN>().unwrap();
        let (_, checksum) = journal::parse_frame_header(header)?;
        apply(
            &mut self.rows,
            payload,
            checksum,
            start + FRAME_HEADER_LEN as u64,
            clock,
        )
    }
}

fn apply(rows: &mut Rows, payload: &[u8], crc: u32, start: u64, clock: Clock) -> io::Result<()> {
    byte_recovery::visit_encoded(payload, crc, |op, _| {
        // Retain even a now-expired predecessor until later Renew records have
        // been seen: a renewal may have extended it before the initial deadline.
        let deadline = match op.expires_at() {
            Some(t) => Some(recovered_deadline(t, clock.wall, clock.mono)?.unwrap_or(clock.mono)),
            None => None,
        };
        match op {
            Operation::Put {
                key,
                value,
                no_evict: false,
                ..
            } => {
                // Postcard borrows this exact slice of the validated frame.
                let offset = start + payload.subslice_range(value).unwrap().start as u64;
                let pos = Position {
                    offset,
                    len: value.len(),
                    crc: crc32fast::hash(value),
                    deadline,
                };
                if let Some(old) = rows.get_mut(key) {
                    *old = pos;
                } else {
                    rows.insert(key.into(), pos);
                }
            }
            Operation::Delete { key } => {
                rows.remove(key);
            }
            Operation::Renew {
                key,
                value_len,
                no_evict: false,
                ..
            } => {
                let old = rows
                    .get_mut(key)
                    .filter(|p| p.len == value_len)
                    .ok_or_else(|| invalid("missing disk renewal predecessor"))?;
                old.deadline = deadline;
            }
            _ => return Err(invalid("unsupported disk record")),
        }
        Ok(())
    })
}
