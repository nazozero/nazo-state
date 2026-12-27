//! WAL record encoding and deadline conversion shared by append and replay.

#[cfg(windows)]
use super::Duration;
use super::{
    ByteStore, Change, Deserialize, Instant, Serialize, SystemTime, hash_redo, io, recovery,
    replay_set, set_redo, zset_redo,
};

// Serde encodes SystemTime as (seconds since the Unix epoch, nanoseconds),
// the same Postcard layout as Duration. Windows SystemTime has 100 ns ticks;
// keep all the bits on the wire until the mapping to a monotonic deadline.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(try_from = "Duration")]
pub(super) struct WireStamp(Duration);

#[cfg(windows)]
impl TryFrom<Duration> for WireStamp {
    type Error = &'static str;

    fn try_from(stamp: Duration) -> Result<Self, Self::Error> {
        // Postcard's original Unix SystemTime tops out at (i64::MAX, 999_999_999).
        if stamp.as_secs() > i64::MAX as u64 {
            return Err("expiration exceeds the WAL timestamp range");
        }
        Ok(Self(stamp))
    }
}

#[cfg(not(windows))]
pub(super) type WireStamp = SystemTime;

#[derive(Serialize, Deserialize)]
pub(super) enum Operation<K, V, S = WireStamp> {
    Put {
        key: K,
        value: V,
        expires_at: Option<S>,
        no_evict: bool,
    },
    Delete {
        key: K,
    },
    Deadline {
        key: K,
        expires_at: S,
    },
    Field {
        key: K,
        offset: usize,
        bytes: V,
    },
    TimedField {
        key: K,
        offset: usize,
        expires_at: S,
        bytes: V,
    },
    Renew {
        key: K,
        value_len: usize,
        expires_at: Option<S>,
        no_evict: bool,
    },
    Suffix {
        key: K,
        old_len: usize,
        prefix: usize,
        bytes: V,
        expires_at: Option<S>,
    },
    SetDelta {
        key: K,
        prior: Option<usize>,
        len: usize,
        edits: Vec<(V, Option<u64>)>,
        expires_at: Option<S>,
        no_evict: bool,
    },
    SetMember {
        key: K,
        member: V,
        add: bool,
        before: usize,
        after: usize,
        expires_at: Option<S>,
    },
    HashDelta {
        key: K,
        prior: Option<usize>,
        len: usize,
        edits: Vec<(V, hash_redo::ResultField<V>)>,
        expires_at: Option<S>,
        no_evict: bool,
    },
    SequenceDelta {
        key: K,
        before: usize,
        after: usize,
        log: V,
        expires_at: Option<S>,
        no_evict: bool,
    },
    ScoreDelta {
        key: K,
        prior: Option<usize>,
        len: usize,
        edits: Vec<(V, Option<u64>)>,
        expires_at: Option<S>,
        no_evict: bool,
    },
    VectorDelta {
        key: K,
        op: u8,
        member: V,
        vector: V,
        attr: Option<V>,
        expires_at: Option<S>,
        no_evict: bool,
    },
    VectorBegin {
        key: K,
        dim: u32,
        input_dim: u32,
        m: u32,
        ef: u32,
        enc: u8,
        start_vec: V,
        expires_at: Option<S>,
        no_evict: bool,
    },
    VectorChunk {
        key: K,
        kind: u8,
        data: V,
    },
}

impl Operation<&[u8], &[u8]> {
    pub(super) fn expires_at(&self) -> Option<WireStamp> {
        match *self {
            Self::Put { expires_at, .. }
            | Self::Renew { expires_at, .. }
            | Self::Suffix { expires_at, .. }
            | Self::SetDelta { expires_at, .. }
            | Self::SetMember { expires_at, .. }
            | Self::HashDelta { expires_at, .. }
            | Self::SequenceDelta { expires_at, .. }
            | Self::ScoreDelta { expires_at, .. }
            | Self::VectorDelta { expires_at, .. }
            | Self::VectorBegin { expires_at, .. } => expires_at,
            Self::Deadline { expires_at, .. } | Self::TimedField { expires_at, .. } => {
                Some(expires_at)
            }
            Self::Delete { .. } | Self::Field { .. } | Self::VectorChunk { .. } => None,
        }
    }

    pub(super) fn replay(
        self,
        table: &mut ByteStore,
        wall: SystemTime,
        mono: Instant,
        _snapshot: Option<&mut recovery::SnapshotReader<'_>>,
    ) -> io::Result<()> {
        match self {
            Self::Put {
                key,
                value,
                expires_at,
                no_evict,
            } => {
                let deadline = match expires_at {
                    None => None,
                    Some(stamp) => match recovered_deadline(stamp, wall, mono)? {
                        Some(at) => Some(at),
                        None => {
                            table.restore(key, None, None);
                            return Ok(());
                        }
                    },
                };
                table.restore(key, Some(value), deadline);
                table.restore_no_evict(key, no_evict)?;
            }
            Self::SetDelta {
                key,
                prior,
                len,
                edits,
                expires_at,
                no_evict,
            } => {
                let at = if let Some(stamp) = expires_at {
                    let Some(t) = recovered_deadline(stamp, wall, mono)? else {
                        table.restore(key, None, None);
                        return Ok(());
                    };
                    Some(t)
                } else {
                    None
                };
                set_redo::apply_delta(table, key, prior, len, &edits, at, no_evict)?;
            }
            Self::HashDelta {
                key,
                prior,
                len,
                edits,
                expires_at,
                no_evict,
            } => {
                let at = if let Some(stamp) = expires_at {
                    let Some(t) = recovered_deadline(stamp, wall, mono)? else {
                        table.restore(key, None, None);
                        return Ok(());
                    };
                    Some(t)
                } else {
                    None
                };
                hash_redo::apply_delta(table, key, prior, len, &edits, at, no_evict)?;
            }
            Self::SequenceDelta {
                key,
                before,
                after,
                log,
                expires_at,
                no_evict,
            } => {
                let at = if let Some(stamp) = expires_at {
                    let Some(t) = recovered_deadline(stamp, wall, mono)? else {
                        table.restore(key, None, None);
                        return Ok(());
                    };
                    Some(t)
                } else {
                    None
                };
                table.restore_sequences(key, before, at, log, after, no_evict)?;
            }
            Self::ScoreDelta {
                key,
                prior,
                len,
                edits,
                expires_at,
                no_evict,
            } => {
                let at = if let Some(stamp) = expires_at {
                    let Some(t) = recovered_deadline(stamp, wall, mono)? else {
                        table.restore(key, None, None);
                        return Ok(());
                    };
                    Some(t)
                } else {
                    None
                };
                zset_redo::apply_delta(table, key, prior, len, &edits, at, no_evict)?;
            }
            #[cfg(not(feature = "vector"))]
            Self::VectorDelta { .. } | Self::VectorBegin { .. } | Self::VectorChunk { .. } => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "vector WAL requires the vector feature",
                ));
            }
            #[cfg(feature = "vector")]
            Self::VectorDelta {
                key,
                op,
                member,
                vector,
                attr,
                expires_at,
                no_evict,
            } => {
                let at = if let Some(stamp) = expires_at {
                    let Some(t) = recovered_deadline(stamp, wall, mono)? else {
                        table.restore(key, None, None);
                        return Ok(());
                    };
                    Some(t)
                } else {
                    None
                };
                let ((dim, m, ef, enc), vector) = if op == 1 {
                    let (config, raw) = postcard::take_from_bytes::<(u32, u32, u32, u8)>(vector)
                        .map_err(codec_error)?;
                    if raw.is_empty() || !raw.len().is_multiple_of(4) {
                        return Err(invalid("invalid FP32 vector payload length"));
                    }
                    (config, raw)
                } else {
                    ((0, 0, 0, 0), vector)
                };
                table.replay_vector_delta(
                    key,
                    op,
                    member,
                    vector,
                    dim as usize,
                    attr,
                    m as usize,
                    ef as usize,
                    enc,
                    at,
                    no_evict,
                    mono,
                )?;
            }
            #[cfg(feature = "vector")]
            Self::VectorBegin {
                key,
                dim,
                input_dim,
                m,
                ef,
                enc,
                start_vec,
                expires_at,
                no_evict,
            } => {
                let reader = _snapshot.ok_or_else(|| invalid("vector outside snapshot"))?;
                if reader.pending.is_some() {
                    return Err(invalid("nested vector snapshot"));
                }
                let deadline = expires_at
                    .map(|stamp| recovered_deadline(stamp, wall, mono))
                    .transpose()?;
                let pending = if deadline == Some(None) {
                    table.restore(key, None, None);
                    None
                } else {
                    use crate::native::vector::diskann_store::PendingVectorRestore;
                    Some(PendingVectorRestore::new(
                        dim as usize,
                        input_dim as usize,
                        m as usize,
                        ef as usize,
                        crate::native::Quantization::from_byte(enc)?,
                        start_vec,
                        deadline.flatten(),
                        no_evict,
                    )?)
                };
                reader.pending = Some((key.to_vec(), pending));
            }
            #[cfg(feature = "vector")]
            Self::VectorChunk { key, kind, data } => {
                let reader = _snapshot.ok_or_else(|| invalid("chunk outside snapshot"))?;
                let (owner, pending) = reader
                    .pending
                    .as_mut()
                    .ok_or_else(|| invalid("missing vector header"))?;
                if owner != key {
                    return Err(invalid("mismatched vector snapshot key"));
                }
                match kind {
                    1 => {
                        if let Some(p) = pending {
                            p.push_logical_chunk(data)?;
                        }
                    }
                    3 => {
                        if let Some((_, Some(p))) = reader.pending.take() {
                            table.finish_vector_restore(key, p, data, reader._dir)?;
                        }
                    }
                    _ => return Err(invalid("unknown vector chunk")),
                }
            }
            Self::SetMember {
                key,
                member,
                add,
                before,
                after,
                expires_at,
            } => {
                if let Some(stamp) = expires_at {
                    let Some(at) = recovered_deadline(stamp, wall, mono)? else {
                        table.restore(key, None, None);
                        return Ok(());
                    };
                    table.suspend_set_deadline(key, at)?;
                    replay_set(table, key, member, add, before, after)?;
                    table.resume_set_deadline(key, at)?;
                } else {
                    replay_set(table, key, member, add, before, after)?;
                }
            }
            Self::Delete { key } => table.restore(key, None, None),
            Self::Deadline { key, expires_at } => {
                if let Some(at) = recovered_deadline(expires_at, wall, mono)? {
                    table.restore_deadline(key, at, mono)?;
                } else {
                    table.restore(key, None, None);
                }
            }
            Self::Field { key, offset, bytes } => {
                table.restore_field(key, offset, bytes, None, mono)?
            }
            Self::Suffix {
                key,
                old_len,
                prefix,
                bytes,
                expires_at,
            } => {
                let at = match expires_at {
                    Some(stamp) => match recovered_deadline(stamp, wall, mono)? {
                        Some(at) => Some(at),
                        None => {
                            table.restore(key, None, None);
                            return Ok(());
                        }
                    },
                    None => None,
                };
                table.restore_suffix(key, old_len, prefix, bytes, at, mono)?;
            }
            Self::Renew { .. } => return Err(invalid("renewal outside ordinary WAL recovery")),
            Self::TimedField {
                key,
                offset,
                expires_at,
                bytes,
            } => {
                if let Some(at) = recovered_deadline(expires_at, wall, mono)? {
                    table.restore_field(key, offset, bytes, Some(at), mono)?;
                } else {
                    table.restore(key, None, None);
                }
            }
        }
        Ok(())
    }
}

pub(super) fn recovered_deadline(
    stamp: WireStamp,
    wall: SystemTime,
    mono: Instant,
) -> io::Result<Option<Instant>> {
    #[cfg(not(windows))]
    let remaining = stamp.duration_since(wall).ok();
    #[cfg(windows)]
    let remaining = match wall.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(base) => stamp.0.checked_sub(base),
        Err(before) => Some(
            stamp
                .0
                .checked_add(before.duration())
                .ok_or_else(|| invalid("recovered deadline exceeds the monotonic clock range"))?,
        ),
    };
    match remaining {
        Some(remaining) if !remaining.is_zero() => mono
            .checked_add(remaining)
            .map(Some)
            .ok_or_else(|| invalid("recovered deadline exceeds the monotonic clock range")),
        _ => Ok(None),
    }
}

// A live compact record must imply a live replay predecessor at every restart
// wall time. Independent clock samples cannot prove this for two finite times.
pub(super) fn can_shorten_deadline(
    old: Option<Instant>,
    new: Option<Instant>,
    fixed_clock: bool,
) -> bool {
    new.is_some_and(|new| old.is_none_or(|old| fixed_clock && new <= old))
}

impl<'a> Operation<Bytes<'a>, Bytes<'a>> {
    pub(super) fn with_no_evict(mut self, enabled: bool) -> Self {
        if let Self::Put { no_evict, .. } | Self::Renew { no_evict, .. } = &mut self {
            *no_evict = enabled;
        }
        self
    }
    pub(super) fn deadline_only(self, renew: bool) -> Self {
        // A full post-image spends exactly the value length beyond a renewal.
        // Avoid deferring a body cheaper than its key and recovery descriptor.
        if renew
            && let Self::Put { key, value, .. } = &self
            && value.0.len() <= key.0.len().saturating_add(recovery::RENEW_BASE_BYTES)
        {
            return self;
        }
        match self {
            Self::Put {
                key,
                value,
                expires_at,
                no_evict,
            } if renew => Self::Renew {
                key,
                value_len: ByteStore::renewal_len(value.0),
                expires_at,
                no_evict,
            },
            Self::Put {
                key,
                expires_at: Some(expires_at),
                ..
            } => Self::Deadline { key, expires_at },
            // The deadline can pass between admission and serialization.
            op => op,
        }
    }
}

/// The existing Postcard WAL encodes byte sequences and byte slices identically.
#[derive(Clone, Copy)]
pub(super) struct Bytes<'a>(pub(super) &'a [u8]);
impl Serialize for Bytes<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(self.0)
    }
}
pub(super) type WalOp<'a> = Operation<Bytes<'a>, Bytes<'a>>;

// Keep creation parameters in the VADD payload, so neither unrelated WAL
// entries nor attribute changes have to carry a vector configuration.
#[cfg(feature = "vector")]
pub(super) fn vector_payload(
    vector: &[f32],
    dim: usize,
    m: usize,
    ef: usize,
    enc: u8,
) -> io::Result<Vec<u8>> {
    let mut payload = Vec::with_capacity(16 + vector.len() * 4);
    postcard::to_io(&(dim as u32, m as u32, ef as u32, enc), &mut payload).map_err(codec_error)?;
    for value in vector {
        payload.extend_from_slice(&value.to_le_bytes());
    }
    Ok(payload)
}

pub(super) fn encode_put(
    key: &[u8],
    value: &[u8],
    mut buf: Vec<u8>,
    prefix: usize,
) -> io::Result<Vec<u8>> {
    let need = key
        .len()
        .checked_add(value.len())
        .and_then(|n| n.checked_add(prefix))
        .and_then(|n| n.checked_add(3 + 2 * (usize::BITS as usize).div_ceil(7)))
        .ok_or_else(|| invalid("byte transaction length overflow"))?;
    if key.len() < 128 && value.len() < 128 {
        let total = prefix + 1 + 1 + 1 + key.len() + 1 + value.len() + 2;
        buf.clear();
        if buf.capacity() < total {
            buf.try_reserve_exact(total - buf.capacity())
                .map_err(io::Error::other)?;
        }
        buf.resize(prefix, 0);
        buf.push(1);
        buf.push(0);
        buf.push(key.len() as u8);
        buf.extend_from_slice(key);
        buf.push(value.len() as u8);
        buf.extend_from_slice(value);
        buf.push(0);
        buf.push(0);
        return Ok(buf);
    }
    buf.try_reserve_exact(need).map_err(io::Error::other)?;
    buf.resize(prefix, 0);
    postcard::to_extend(
        &[WalOp::Put {
            key: Bytes(key),
            value: Bytes(value),
            expires_at: None,
            no_evict: false,
        }][..],
        buf,
    )
    .map_err(codec_error)
}

#[inline]
fn push_varint(buf: &mut Vec<u8>, mut v: usize) {
    while v >= 0x80 {
        buf.push((v as u8 & 0x7F) | 0x80);
        v >>= 7;
    }
    buf.push(v as u8);
}

/// Encode `entries.len()` unconditional `Operation::Put` records into one contiguous
/// `NZSTLOG1` WAL frame, byte-identical to `postcard::to_extend(&[WalOp::Put...])`.
pub(super) fn encode_put_many(
    entries: &[(&[u8], &[u8])],
    protected: &[bool],
    mut buf: Vec<u8>,
    prefix: usize,
) -> io::Result<Vec<u8>> {
    let est: usize = prefix
        + 4
        + entries
            .iter()
            .map(|(k, v)| 1 + 2 + k.len() + 2 + v.len() + 2)
            .sum::<usize>();
    buf.clear();
    if buf.capacity() < est {
        buf.try_reserve_exact(est - buf.capacity())
            .map_err(io::Error::other)?;
    }
    buf.resize(prefix, 0);
    push_varint(&mut buf, entries.len());
    for (&(key, value), &no_evict) in entries.iter().zip(protected) {
        buf.push(0); // Operation::Put variant 0
        push_varint(&mut buf, key.len());
        buf.extend_from_slice(key);
        push_varint(&mut buf, value.len());
        buf.extend_from_slice(value);
        buf.push(0); // expires_at = None
        buf.push(u8::from(no_evict));
    }
    Ok(buf)
}
// The final field of a standalone Put frame is a Postcard bool. It can be
// filled under the row guard without re-encoding or copying its value.
pub(super) fn set_put_frame_metadata(frame: &mut [u8], no_evict: bool) {
    *frame.last_mut().expect("complete Put frame") = u8::from(no_evict);
}
pub(super) fn operation<'a, V: AsRef<[u8]>>(
    key: &'a [u8],
    change: &'a Change<V>,
    times: impl FnOnce() -> io::Result<(SystemTime, Instant)>,
) -> io::Result<Option<WalOp<'a>>> {
    let op = match change {
        Change::Keep => return Ok(None),
        Change::Delete => Operation::Delete { key: Bytes(key) },
        Change::Put { value, expires_at } => {
            put_operation(key, value.as_ref(), *expires_at, times)?
        }
    };
    Ok(Some(op))
}

pub(super) fn put_operation<'a>(
    key: &'a [u8],
    value: &'a [u8],
    expires_at: Option<Instant>,
    times: impl FnOnce() -> io::Result<(SystemTime, Instant)>,
) -> io::Result<WalOp<'a>> {
    let stamp = if let Some(at) = expires_at {
        let (wall, mono) = times()?;
        if at <= mono {
            return Ok(Operation::Delete { key: Bytes(key) });
        }
        absolute_deadline(Some(at), wall, mono)?
    } else {
        None
    };
    Ok(Operation::Put {
        key: Bytes(key),
        value: Bytes(value),
        expires_at: stamp,
        no_evict: false,
    })
}
pub(super) fn absolute_deadline(
    deadline: Option<Instant>,
    wall: SystemTime,
    mono: Instant,
) -> io::Result<Option<WireStamp>> {
    deadline
        .map(|at| {
            let elapsed = at.saturating_duration_since(mono);
            #[cfg(not(windows))]
            let stamp = wall.checked_add(elapsed);
            #[cfg(windows)]
            let stamp = match wall.duration_since(SystemTime::UNIX_EPOCH) {
                Ok(base) => base.checked_add(elapsed),
                Err(before) => elapsed.checked_sub(before.duration()),
            }
            .and_then(|stamp| WireStamp::try_from(stamp).ok());
            stamp.ok_or_else(|| invalid("expiration exceeds the wall clock range"))
        })
        .transpose()
}
pub(super) fn codec_error(error: postcard::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}
pub(super) fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}
