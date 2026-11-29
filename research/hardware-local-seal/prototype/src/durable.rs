//! Small synchronous-publication experiment, not a storage engine.
//!
//! A journal error stops this writer permanently. A complete but unacknowledged
//! log record may survive and be replayed. Native payload recovery, concurrent
//! writers, log compaction and in-place restart are deliberately not implemented.

use crate::group::{self, Reader, Writer};
use std::io::{self, Write};

/// `append` can leave a partial or complete record when returning an error.
/// Successful `sync_data` establishes the experiment's durability boundary.
pub trait Journal {
    fn append(&mut self, record: &[u8]) -> io::Result<()>;
    fn sync_data(&mut self) -> io::Result<()>;
}

impl Journal for std::fs::File {
    fn append(&mut self, record: &[u8]) -> io::Result<()> {
        self.write_all(record)
    }

    fn sync_data(&mut self) -> io::Result<()> {
        std::fs::File::sync_data(self)
    }
}

#[derive(Debug)]
pub enum Error {
    EmptyGroup,
    FailedStop,
    GenerationExhausted,
    RecordTooLarge,
    Allocation,
    /// No publication, but a complete record might nevertheless reach storage.
    Append(io::Error),
    /// No publication. Durability is uncertain; retry on this domain is refused.
    Sync(io::Error),
    /// The intent is irrevocably durable; recovery may publish it.
    DurableButUnpublished(group::Error),
    MissingCheckpoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Receipt {
    pub sequence: u64,
    pub stores: usize,
    pub changed: bool,
}

pub struct SyncedGroup<J, const K: usize, const RA: bool = false> {
    writer: Writer<K, RA>,
    journal: J,
    current: [u16; K],
    // Fresh-journal prototype: each nontrivial record is exactly one generation.
    sequence: u64,
    stopped: bool,
}

// Standard reflected IEEE CRC-32. This detects the modeled torn records; it
// is not an authenticated or collision-free test of arbitrary corruption.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

fn record_len<const K: usize>() -> Result<usize, Error> {
    K.checked_mul(2)
        .and_then(|n| n.checked_add(16))
        .ok_or(Error::RecordTooLarge)
}

fn encode<const K: usize>(sequence: u64, values: [u16; K]) -> Result<Vec<u8>, Error> {
    let len = record_len::<K>()?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(len)
        .map_err(|_| Error::Allocation)?;
    bytes.extend_from_slice(b"LSR4");
    bytes.extend_from_slice(&sequence.to_le_bytes());
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&crc32(&bytes).to_le_bytes());
    Ok(bytes)
}

impl<J: Journal, const K: usize, const RA: bool> SyncedGroup<J, K, RA> {
    /// The caller provides a fresh empty journal positioned at its start.
    /// File creation/namespace durability is outside this experiment's contract.
    pub fn new(mut journal: J, initial: [u16; K]) -> Result<(Self, Reader<K, RA>), Error> {
        if K == 0 {
            return Err(Error::EmptyGroup);
        }
        // Allocate the shared representation and record before any durable intent.
        let (writer, reader) = group::new::<K, RA>(initial);
        let checkpoint = encode(0, initial)?;
        journal.append(&checkpoint).map_err(Error::Append)?;
        journal.sync_data().map_err(Error::Sync)?;
        Ok((
            Self {
                writer,
                journal,
                current: initial,
                sequence: 0,
                stopped: false,
            },
            reader,
        ))
    }

    /// An Ok receipt acknowledges both successful log sync and sealed publication.
    /// No raw Writer or Repair is exposed, preserving the preflight invariant.
    pub fn publish(&mut self, next: [u16; K]) -> Result<Receipt, Error> {
        if self.stopped {
            return Err(Error::FailedStop);
        }
        if next == self.current {
            return Ok(Receipt {
                sequence: self.sequence,
                stores: 0,
                changed: false,
            });
        }
        if self.sequence == u64::from(group::MAX_GENERATION) {
            return Err(Error::GenerationExhausted);
        }
        let sequence = self.sequence + 1; // bounded by the checked 31-bit horizon
        let record = encode(sequence, next)?;
        // From the first append, an error has uncertain durable consequences.
        // Retire this domain unless the entire operation reaches its acknowledgement.
        self.stopped = true;
        self.journal.append(&record).map_err(Error::Append)?;
        self.journal.sync_data().map_err(Error::Sync)?;
        // First exposure of a Repair is AFTER sync succeeds. Its Drop completion
        // can therefore only publish an already durable intent.
        let cost = self
            .writer
            .replace_group(next)
            .map_err(Error::DurableButUnpublished)?;
        self.current = next;
        self.sequence = sequence;
        self.stopped = false;
        Ok(Receipt {
            sequence,
            stores: cost.stores,
            changed: true,
        })
    }

    /// User preparation runs once, before record encoding, I/O or publication.
    pub fn update_with<F>(&mut self, prepare: F) -> Result<Receipt, Error>
    where
        F: FnOnce([u16; K]) -> [u16; K],
    {
        if self.stopped {
            return Err(Error::FailedStop);
        }
        let next = prepare(self.current);
        self.publish(next)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recovered<const K: usize> {
    pub sequence: u64,
    pub values: [u16; K],
    pub valid_bytes: usize,
    pub rejected_tail: bool,
}

/// Recover complete, CRC-valid, consecutively numbered records from a byte
/// prefix. Stop at the first damaged record; never skip ahead to later bytes.
/// This does not make the remaining file safe for appending. A live restart
/// must truncate/repair the rejected tail and successfully sync before reuse,
/// or create and durably install a new checkpoint journal.
pub fn recover<const K: usize>(bytes: &[u8]) -> Result<Recovered<K>, Error> {
    if K == 0 {
        return Err(Error::EmptyGroup);
    }
    let len = record_len::<K>()?;
    let mut recovered = None;
    let mut expected = 0u64;
    for record in bytes.chunks_exact(len) {
        let crc_offset = len - 4;
        let seq = u64::from_le_bytes(record[4..12].try_into().expect("fixed record"));
        let stored_crc = u32::from_le_bytes(record[crc_offset..].try_into().expect("fixed CRC"));
        if &record[..4] != b"LSR4" || seq != expected || stored_crc != crc32(&record[..crc_offset])
        {
            break;
        }
        let values = std::array::from_fn(|i| {
            u16::from_le_bytes(
                record[12 + 2 * i..14 + 2 * i]
                    .try_into()
                    .expect("fixed scalar"),
            )
        });
        let valid_bytes = recovered
            .as_ref()
            .map_or(len, |r: &Recovered<K>| r.valid_bytes + len);
        recovered = Some(Recovered {
            sequence: seq,
            values,
            valid_bytes,
            rejected_tail: valid_bytes != bytes.len(),
        });
        let Some(next) = expected.checked_add(1) else {
            break;
        };
        expected = next;
    }
    recovered.ok_or(Error::MissingCheckpoint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct MemoryJournal {
        bytes: Vec<u8>,
        stable_len: usize,
        fail_append_at: Option<usize>,
        fail_sync: bool,
    }
    impl Journal for MemoryJournal {
        fn append(&mut self, record: &[u8]) -> io::Result<()> {
            if let Some(cut) = self.fail_append_at {
                self.bytes
                    .extend_from_slice(&record[..cut.min(record.len())]);
                return Err(io::Error::other("injected append failure"));
            }
            self.bytes.extend_from_slice(record);
            Ok(())
        }
        fn sync_data(&mut self) -> io::Result<()> {
            if self.fail_sync {
                return Err(io::Error::other("injected sync failure"));
            }
            self.stable_len = self.bytes.len();
            Ok(())
        }
    }

    #[test]
    fn ack_requires_sync_and_every_torn_tail_preserves_checkpoint() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        let (mut w, r) = SyncedGroup::<_, 3, true>::new(MemoryJournal::default(), [0; 3]).unwrap();
        let receipt = w.publish([1, 2, 3]).unwrap();
        assert_eq!(receipt.sequence, 1);
        assert_eq!(r.read_all(), [1, 2, 3]);
        assert_eq!(
            recover::<3>(&w.journal.bytes[..w.journal.stable_len])
                .unwrap()
                .values,
            [1, 2, 3]
        );
        let len = record_len::<3>().unwrap();
        for cut in len..2 * len {
            let recovered = recover::<3>(&w.journal.bytes[..cut]).unwrap();
            assert_eq!(recovered.values, [0; 3]);
            assert_eq!(recovered.valid_bytes, len);
        }
        let mut corrupt = w.journal.bytes.clone();
        corrupt[len + 13] ^= 0x80;
        assert_eq!(recover::<3>(&corrupt).unwrap().values, [0; 3]);
    }

    #[test]
    fn io_failure_keeps_visible_old_and_stops_further_publication() {
        for append_cut in [Some(0), Some(7), Some(record_len::<3>().unwrap()), None] {
            let (mut w, r) =
                SyncedGroup::<_, 3, true>::new(MemoryJournal::default(), [4; 3]).unwrap();
            w.journal.fail_append_at = append_cut;
            w.journal.fail_sync = append_cut.is_none();
            assert!(w.publish([1, 2, 3]).is_err());
            assert_eq!(r.read_all(), [4; 3]);
            let before = w.journal.bytes.len();
            assert!(matches!(w.publish([9; 3]), Err(Error::FailedStop)));
            assert_eq!(w.journal.bytes.len(), before);
            // Failed I/O may have left a full intent. Replaying that pending
            // invocation is allowed, although no success was returned.
            let recovered = recover::<3>(&w.journal.bytes).unwrap();
            assert!(recovered.values == [4; 3] || recovered.values == [1, 2, 3]);
        }
    }

    #[test]
    fn preparation_panic_and_exhaustion_precede_any_append() {
        let (mut w, r) = SyncedGroup::<_, 3, false>::new(MemoryJournal::default(), [0; 3]).unwrap();
        let before = w.journal.bytes.len();
        let called = AtomicUsize::new(0);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = w.update_with(|_| {
                called.fetch_add(1, Ordering::Relaxed);
                panic!("injected preparation panic");
            });
        }));
        assert!(result.is_err());
        assert_eq!(called.load(Ordering::Relaxed), 1);
        assert_eq!(w.journal.bytes.len(), before);
        assert_eq!(r.read_all(), [0; 3]);
        w.sequence = u64::from(group::MAX_GENERATION);
        assert!(matches!(w.publish([1; 3]), Err(Error::GenerationExhausted)));
        assert_eq!(w.journal.bytes.len(), before);
        assert!(!w.publish([0; 3]).unwrap().changed);
    }

    #[test]
    fn negative_control_repair_before_failed_sync_still_publishes_on_drop() {
        let (mut writer, reader) = group::new::<3, false>([0; 3]);
        let mut journal = MemoryJournal {
            fail_sync: true,
            ..MemoryJournal::default()
        };
        {
            let mut repair = writer.begin_group([1, 2, 3]).unwrap();
            assert!(matches!(repair.step(), Some(group::Step::Install { .. })));
            journal.append(&encode(1, [1, 2, 3]).unwrap()).unwrap();
            assert!(journal.sync_data().is_err());
            // Return/unwind drops Repair and commits despite failed durability.
        }
        assert_eq!(reader.read_all(), [1, 2, 3]);
        assert_eq!(journal.stable_len, 0);
    }

    #[test]
    fn negative_control_appending_after_broken_tail_loses_later_record() {
        let first = encode(0, [0; 3]).unwrap();
        let broken = encode(1, [1; 3]).unwrap();
        let later = encode(2, [2; 3]).unwrap();
        let mut bytes = first;
        bytes.extend_from_slice(&broken[..7]);
        bytes.extend_from_slice(&later);
        assert_eq!(recover::<3>(&bytes).unwrap().values, [0; 3]);
    }

    #[test]
    fn actual_file_sync_smoke_and_restart_normalization() {
        use std::fs::{self, OpenOptions};
        use std::time::{SystemTime, UNIX_EPOCH};
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "local-seal-sync-{}-{nonce}.bin",
            std::process::id()
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .unwrap();
        let (mut w, r) = SyncedGroup::<_, 3, true>::new(file, [0; 3]).unwrap();
        w.publish([3, 5, 7]).unwrap();
        assert_eq!(r.read_all(), [3, 5, 7]);
        drop(w);
        drop(r);
        let bytes = fs::read(&path).unwrap();
        let recovered = recover::<3>(&bytes).unwrap();
        assert_eq!(recovered.values, [3, 5, 7]);
        // A restarted process has no surviving old readers. Rebuild canonical
        // generation-zero bases instead of interpreting old in-memory tag bits.
        let (mut fresh_writer, fresh_reader) = group::new::<3, true>(recovered.values);
        fresh_writer.replace_group([11, 13, 17]).unwrap();
        assert_eq!(fresh_reader.read_all(), [11, 13, 17]);
        fs::remove_file(path).unwrap();
    }
}
