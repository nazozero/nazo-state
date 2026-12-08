//! Ordinary WAL replay. A renewal can make an expired predecessor visible again.
//! Remember only currently unresolved live keys. A second pass on the locked
//! inode reconstructs their bodies and field edits when they survive the prefix.
use super::{Operation, byte_recovery, invalid, recovered_deadline};
use crate::ByteStore;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Seek, SeekFrom},
    time::{Instant, SystemTime},
};

#[cfg(target_os = "linux")]
use std::io::Read;

type Stamp = Option<SystemTime>;
type Op<'a> = Operation<&'a [u8], &'a [u8]>;

struct Pending {
    final_stamp: Stamp,
    value_len: usize,
    // During the second pass None means the key has no physical predecessor.
    predecessor: Option<(usize, Stamp)>,
}

impl Op<'_> {
    fn key(&self) -> &[u8] {
        match self {
            Self::Put { key, .. }
            | Self::Delete { key }
            | Self::Deadline { key, .. }
            | Self::Field { key, .. }
            | Self::TimedField { key, .. }
            | Self::Renew { key, .. } => key,
        }
    }
}

pub(crate) struct Recovery<'a> {
    table: &'a mut ByteStore,
    wall: SystemTime,
    mono: Instant,
    window: Vec<u8>,
}

impl<'a> Recovery<'a> {
    pub(crate) fn new(table: &'a mut ByteStore, wall: SystemTime, mono: Instant) -> Self {
        Self {
            table,
            wall,
            mono,
            window: Vec::new(),
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn extent(&mut self, r: &mut dyn Read, n: usize, crc: u32) -> io::Result<()> {
        byte_recovery::visit(r, n, crc, &mut self.window, |op| {
            op.replay(self.table, self.wall, self.mono)
        })
    }

    pub(crate) fn ordinary(&mut self, file: &mut File) -> io::Result<Option<u64>> {
        let mut waiting = HashMap::new();
        let length = file.metadata()?.len();
        let mut rebuild_end = 0;
        let suffix = crate::journal::scan(file, length, &mut |reader, n, crc, end| {
            byte_recovery::visit(reader, n, crc, &mut self.window, |op| {
                first(op, self.table, self.wall, self.mono, &mut waiting, || {
                    rebuild_end = end
                })
            })
        })?;
        if !waiting.is_empty() {
            file.seek(SeekFrom::Start(0))?;
            // The first pass validated the entire locked file. Every update of
            // an unresolved row marked its complete frame; later frames cannot
            // contribute to the bodies or final deadlines we are reconstructing.
            let again = crate::journal::scan(file, rebuild_end, &mut |reader, n, crc, _| {
                byte_recovery::visit(reader, n, crc, &mut self.window, |op| {
                    if let Some(row) = waiting.get_mut(op.key()) {
                        rebuild(op, row, self.table, self.mono)?;
                    }
                    Ok(())
                })
            })?;
            if again.is_some() || file.metadata()?.len() != length {
                return Err(invalid("ordinary WAL prefix changed during recovery"));
            }
            for (key, row) in waiting {
                if row.predecessor != Some((row.value_len, row.final_stamp)) {
                    return Err(invalid("renewed value lacks a matching predecessor"));
                }
                if let Some(stamp) = row.final_stamp {
                    let at = recovered_deadline(stamp, self.wall, self.mono)?
                        .ok_or_else(|| invalid("unresolved expired renewal"))?;
                    self.table.restore_deadline(&key, at, self.mono)?;
                }
            }
        }
        Ok(suffix)
    }
}

fn first(
    op: Op<'_>,
    table: &mut ByteStore,
    wall: SystemTime,
    mono: Instant,
    waiting: &mut HashMap<Vec<u8>, Pending>,
    touched: impl FnOnce(),
) -> io::Result<()> {
    if let Operation::Renew {
        key,
        value_len,
        expires_at,
    } = op
    {
        // The outer option distinguishes a dead row from a permanent one.
        let deadline = match expires_at {
            Some(stamp) => recovered_deadline(stamp, wall, mono)?.map(Some),
            None => Some(None),
        };
        if table.restore_renewal(key, value_len, deadline, mono)? {
            return Ok(());
        }
        if let Some(row) = waiting.get_mut(key) {
            if row.value_len != value_len {
                return Err(invalid("renewal length mismatch"));
            }
            if deadline.is_some() {
                touched();
                row.final_stamp = expires_at;
            } else {
                waiting.remove(key);
            }
        } else if deadline.is_some() {
            touched();
            waiting.insert(
                key.to_vec(),
                Pending {
                    final_stamp: expires_at,
                    value_len,
                    predecessor: None,
                },
            );
        }
        return Ok(());
    }
    if waiting.is_empty() {
        return op.replay(table, wall, mono);
    }
    let Some(row) = waiting.get_mut(op.key()) else {
        return op.replay(table, wall, mono);
    };
    touched();
    match op {
        Operation::Put { key, .. } | Operation::Delete { key } => {
            waiting.remove(key);
            op.replay(table, wall, mono)
        }
        Operation::Deadline { key, expires_at } => {
            if recovered_deadline(expires_at, wall, mono)?.is_none() {
                waiting.remove(key);
            } else if row.final_stamp.is_none_or(|old| expires_at <= old) {
                row.final_stamp = Some(expires_at);
            } else {
                return Err(invalid("deadline lacks a matching predecessor"));
            }
            Ok(())
        }
        Operation::Field { offset, bytes, .. } if row.final_stamp.is_none() => {
            check_field(row.value_len, offset, bytes.len())
        }
        Operation::TimedField {
            offset,
            bytes,
            expires_at,
            ..
        } if row.final_stamp == Some(expires_at) => check_field(row.value_len, offset, bytes.len()),
        _ => Err(invalid("field redo lacks a matching predecessor")),
    }
}

fn check_field(len: usize, offset: usize, width: usize) -> io::Result<()> {
    if offset > len || width > len - offset {
        return Err(invalid("field redo exceeds value"));
    }
    Ok(())
}
fn rebuild(op: Op<'_>, row: &mut Pending, table: &mut ByteStore, mono: Instant) -> io::Result<()> {
    // A fixed-width edit cannot change size. An older generation of a different
    // size can be validated without ever copying its body into the private table.
    match op {
        Operation::Put {
            key,
            value,
            expires_at,
        } => {
            if value.len() == row.value_len {
                table.restore(key, Some(value), None);
            } else if row.predecessor.is_some_and(|(len, _)| len == row.value_len) {
                table.restore(key, None, None);
            }
            row.predecessor = Some((value.len(), expires_at));
        }
        Operation::Delete { key } => {
            if row.predecessor.is_some_and(|(len, _)| len == row.value_len) {
                table.restore(key, None, None);
            }
            row.predecessor = None;
        }
        Operation::Deadline { expires_at, .. } => {
            let Some((_, old)) = row.predecessor.as_mut() else {
                return Err(invalid("deadline lacks a predecessor"));
            };
            if old.is_some_and(|t| expires_at > t) {
                return Err(invalid("deadline lacks a matching predecessor"));
            }
            *old = Some(expires_at);
        }
        Operation::Renew {
            value_len,
            expires_at,
            ..
        } => {
            let Some((len, old)) = row.predecessor.as_mut() else {
                return Err(invalid("renewal lacks a predecessor"));
            };
            if *len != value_len {
                return Err(invalid("renewal length mismatch"));
            }
            *old = expires_at;
        }
        Operation::Field { key, offset, bytes } => {
            rebuild_field(row, key, offset, bytes, None, table, mono)?
        }
        Operation::TimedField {
            key,
            offset,
            bytes,
            expires_at,
        } => rebuild_field(row, key, offset, bytes, Some(expires_at), table, mono)?,
    }
    Ok(())
}
fn rebuild_field(
    row: &Pending,
    key: &[u8],
    offset: usize,
    bytes: &[u8],
    stamp: Stamp,
    table: &mut ByteStore,
    mono: Instant,
) -> io::Result<()> {
    let Some((len, old)) = row.predecessor else {
        return Err(invalid("field redo lacks a matching predecessor"));
    };
    if old != stamp {
        return Err(invalid("field redo lacks a matching predecessor"));
    }
    if len == row.value_len {
        table.restore_field(key, offset, bytes, None, mono)
    } else {
        check_field(len, offset, bytes.len())
    }
}

pub(super) const RENEW_BASE_BYTES: usize = size_of::<(Vec<u8>, Pending)>();
