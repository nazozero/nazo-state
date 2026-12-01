//! Two complete-transaction journals with an authoritative snapshot and cutoff.
//!
//! A transaction is never split across lanes. Its global sequence is assigned
//! while the ordinary store locks are held, and each lane stores strictly
//! increasing sequences. Recovery merges the lanes in that sequence order.
//! The control snapshot and its cutoff share one checksummed atomic replacement;
//! only after that replacement is durable may either old lane be discarded.

use crate::journal::{FrameReader, Journal};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const LANES: usize = 2;
// The zero first byte denotes an empty Postcard Vec in the legacy payload
// schema. The following nonempty bytes therefore make legacy opens fail their
// existing trailing-byte check, rather than silently expose an empty database.
const CONTROL_MAGIC: &[u8; 8] = b"\0NZPAR01";
const LANE_MAGIC: &[u8; 8] = b"\0NZLAN01";
const CONTROL_HEADER: usize = 40;
const LANE_HEADER: usize = 48;
type Identity = [u8; 16];

struct Control {
    identity: Identity,
    cutoff: u64,
    snapshot: Vec<u8>,
}

pub(crate) struct ParallelJournal {
    control: Journal,
    identity: Identity,
    // The caller supplies the current, fully quiescent ticket on checkpoint.
    // At least the previously recovered/snapshotted history must be included.
    minimum_cutoff: u64,
}

impl ParallelJournal {
    pub(crate) fn open(
        directory: &Path,
        mut replay: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<(Self, [Journal; LANES], u64)> {
        // Initialization creates the control journal BEFORE either lane. Thus
        // existing lanes cannot legitimately accompany a missing control file.
        // In particular, do not recreate authority after a checkpoint cleared
        // both data journals: its snapshot may be the only remaining history.
        if !directory.join("state.wal").try_exists()? {
            for lane in 0..LANES {
                if lane_path(directory, lane).try_exists()? {
                    return Err(invalid("parallel journal is missing its control file"));
                }
            }
        }
        let mut recovered_control = None;
        let mut control = Journal::open(directory, |bytes| {
            if recovered_control.is_some() {
                return Err(invalid("parallel control contains multiple records"));
            }
            recovered_control = Some(decode_control(bytes)?);
            Ok(())
        })?;
        let initializing = recovered_control.is_none();

        // An existing control makes both lane names authoritative. In
        // particular, Journal::open must never silently recreate a lost lane.
        // The control journal owns the directory lock throughout these checks.
        if !initializing {
            for lane in 0..LANES {
                let path = lane_path(directory, lane).join("state.wal");
                if !path.is_file() {
                    return Err(invalid("parallel journal is missing a required lane"));
                }
            }
        }

        let mut identities = [None; LANES];
        let mut bases = [0; LANES];
        let mut maxima = [0; LANES];
        let mut opened = Vec::with_capacity(LANES);
        for lane in 0..LANES {
            let mut saw_header = false;
            let journal = Journal::open(&lane_path(directory, lane), |bytes| {
                if !saw_header {
                    let (identity, base) = decode_lane_header(bytes, lane)?;
                    identities[lane] = Some(identity);
                    bases[lane] = base;
                    maxima[lane] = base;
                    if base > recovered_control.as_ref().map_or(0, |root| root.cutoff) {
                        return Err(invalid("parallel control is older than a cleared lane"));
                    }
                    saw_header = true;
                    return Ok(());
                }
                // Before control initialization succeeds, no transaction can
                // legally be issued. Do not erase a pre-existing data journal.
                if initializing {
                    return Err(invalid(
                        "uninitialized parallel directory already contains lane data",
                    ));
                }
                let (sequence, _) = decode_record(bytes)?;
                if sequence <= maxima[lane] {
                    return Err(invalid("parallel lane sequences are not increasing"));
                }
                maxima[lane] = sequence;
                Ok(())
            })?;
            if !initializing && !saw_header {
                return Err(invalid("parallel lane has no identity header"));
            }
            opened.push(journal);
        }
        let mut lanes: [Journal; LANES] = opened
            .try_into()
            .unwrap_or_else(|_| unreachable!("exactly two journals were opened"));

        let identity = recovered_control.as_ref().map_or_else(
            || {
                identities
                    .into_iter()
                    .flatten()
                    .next()
                    .unwrap_or_else(new_identity)
            },
            |root| root.identity,
        );
        if identities
            .iter()
            .flatten()
            .any(|existing| *existing != identity)
        {
            return Err(invalid("parallel journal database identities do not match"));
        }

        if initializing {
            for (lane, journal) in lanes.iter_mut().enumerate() {
                if identities[lane].is_none() {
                    let header = encode_lane_header(identity, lane, 0);
                    journal.append_batch(std::iter::once(header.as_slice()))?;
                }
            }
            // Every lane file, its marker and its directory entry are durable
            // before the control makes this a usable parallel database.
            control.checkpoint(&encode_control(identity, 0, &[]))?;
            return Ok((
                Self {
                    control,
                    identity,
                    minimum_cutoff: 0,
                },
                lanes,
                0,
            ));
        }

        let root = recovered_control.unwrap();
        let maximum = maxima.into_iter().fold(root.cutoff, u64::max);
        if !root.snapshot.is_empty() {
            replay(&root.snapshot)?;
        }
        let cutoff = root.cutoff;
        drop(root);

        // The first pass used the ordinary journal's recovery, including its
        // incomplete-tail repair and sync. This second bounded-memory pass
        // merges two checked frame cursors: no whole-WAL payload cache or
        // per-record dependency table is retained, even after large histories.
        let mut left = lanes[0].frames()?;
        let mut right = lanes[1].frames()?;
        check_cursor_header(&mut left, identity, 0, bases[0])?;
        check_cursor_header(&mut right, identity, 1, bases[1])?;
        let mut a = next_record(&mut left)?;
        let mut b = next_record(&mut right)?;
        let mut previous = 0;
        loop {
            let use_left = match (a, b) {
                (None, None) => break,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (Some((a, _)), Some((b, _))) => a <= b,
            };
            let (sequence, payload) = if use_left { a.unwrap() } else { b.unwrap() };
            // Also check old records below the snapshot cutoff: silently
            // ignoring duplicate identifiers would hide on-disk corruption.
            if sequence <= previous {
                return Err(invalid("duplicate or unordered global journal sequence"));
            }
            previous = sequence;
            if sequence > cutoff {
                replay(payload)?;
            }
            if use_left {
                a = next_record(&mut left)?;
            } else {
                b = next_record(&mut right)?;
            }
        }

        Ok((
            Self {
                control,
                identity,
                minimum_cutoff: maximum,
            },
            lanes,
            maximum,
        ))
    }

    /// All store shards and both idle lanes must be exclusively owned by caller.
    pub(crate) fn checkpoint(
        &mut self,
        cutoff: u64,
        payload: &[u8],
        lanes: &mut [Journal; LANES],
    ) -> io::Result<()> {
        if cutoff < self.minimum_cutoff || payload.is_empty() {
            return Err(invalid("invalid parallel snapshot cutoff or payload"));
        }
        // The new snapshot contains the exact cutoff in the SAME CRC frame.
        // Journal::checkpoint syncs the replacement and then its directory.
        self.control
            .checkpoint(&encode_control(self.identity, cutoff, payload))?;
        self.minimum_cutoff = cutoff;
        for (lane, journal) in lanes.iter_mut().enumerate() {
            journal.checkpoint(&encode_lane_header(self.identity, lane, cutoff))?;
        }
        Ok(())
    }
}

fn lane_path(directory: &Path, lane: usize) -> PathBuf {
    directory.join(format!("lane-{lane}"))
}

fn new_identity() -> Identity {
    let random = RandomState::new();
    let mut identity = [0; 16];
    identity[..8].copy_from_slice(&random.hash_one(0u64).to_le_bytes());
    identity[8..].copy_from_slice(&random.hash_one(1u64).to_le_bytes());
    identity
}

fn encode_control(identity: Identity, cutoff: u64, payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(CONTROL_HEADER + payload.len());
    bytes.extend_from_slice(CONTROL_MAGIC);
    bytes.extend_from_slice(&identity);
    bytes.extend_from_slice(&(LANES as u64).to_le_bytes());
    bytes.extend_from_slice(&cutoff.to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

fn decode_control(bytes: &[u8]) -> io::Result<Control> {
    if bytes.len() < CONTROL_HEADER || &bytes[..8] != CONTROL_MAGIC {
        return Err(invalid(
            "not a parallel journal; legacy databases require the ordinary open API",
        ));
    }
    if u64::from_le_bytes(bytes[24..32].try_into().unwrap()) != LANES as u64 {
        return Err(invalid("unsupported parallel lane count"));
    }
    let cutoff = u64::from_le_bytes(bytes[32..40].try_into().unwrap());
    if cutoff != 0 && bytes.len() == CONTROL_HEADER {
        return Err(invalid("parallel cutoff has no snapshot"));
    }
    Ok(Control {
        identity: bytes[8..24].try_into().unwrap(),
        cutoff,
        snapshot: bytes[CONTROL_HEADER..].to_vec(),
    })
}

fn encode_lane_header(identity: Identity, lane: usize, cutoff: u64) -> [u8; LANE_HEADER] {
    let mut bytes = [0; LANE_HEADER];
    bytes[..8].copy_from_slice(LANE_MAGIC);
    bytes[8..24].copy_from_slice(&identity);
    bytes[24..32].copy_from_slice(&(lane as u64).to_le_bytes());
    // A cleared lane remembers which authoritative snapshot replaced its data.
    // This distinguishes retryable initialization from a lost/truncated control
    // snapshot without adding any extra files, syncs, or per-transaction state.
    bytes[32..40].copy_from_slice(&cutoff.to_le_bytes());
    // The final zero is a reserved sequence, making a repeated marker invalid
    // as a transaction record, independently of the application's payload type.
    bytes
}

fn decode_lane_header(bytes: &[u8], lane: usize) -> io::Result<(Identity, u64)> {
    if bytes.len() != LANE_HEADER
        || &bytes[..8] != LANE_MAGIC
        || u64::from_le_bytes(bytes[24..32].try_into().unwrap()) != lane as u64
        || bytes[40..48] != [0; 8]
    {
        return Err(invalid("invalid parallel lane identity header"));
    }
    Ok((
        bytes[8..24].try_into().unwrap(),
        u64::from_le_bytes(bytes[32..40].try_into().unwrap()),
    ))
}

fn check_cursor_header<R: Read>(
    reader: &mut FrameReader<R>,
    identity: Identity,
    lane: usize,
    cutoff: u64,
) -> io::Result<()> {
    let header = reader
        .next()?
        .ok_or_else(|| invalid("parallel lane has no identity header"))?;
    if decode_lane_header(header, lane)? != (identity, cutoff) {
        return Err(invalid("parallel lane identity changed during recovery"));
    }
    Ok(())
}

fn decode_record(bytes: &[u8]) -> io::Result<(u64, &[u8])> {
    let end = bytes
        .len()
        .checked_sub(8)
        .ok_or_else(|| invalid("parallel transaction has no sequence"))?;
    let sequence = u64::from_le_bytes(bytes[end..].try_into().unwrap());
    if sequence == 0 {
        return Err(invalid(
            "zero is reserved for parallel lane identity headers",
        ));
    }
    Ok((sequence, &bytes[..end]))
}

fn next_record<R: Read>(reader: &mut FrameReader<R>) -> io::Result<Option<(u64, &[u8])>> {
    reader.next()?.map(decode_record).transpose()
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            let root = std::env::var_os("NAZO_TEST_DIRECTORY")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            Self(root.join(format!(
                "nazo-parallel-journal-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            )))
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn append(lane: &mut Journal, sequence: u64, payload: &[u8]) {
        let mut bytes = payload.to_vec();
        bytes.extend_from_slice(&sequence.to_le_bytes());
        lane.append_batch(std::iter::once(bytes.as_slice()))
            .unwrap();
    }

    fn recovered(directory: &Path) -> (Vec<Vec<u8>>, u64) {
        let mut records = Vec::new();
        let (control, lanes, maximum) = ParallelJournal::open(directory, |bytes| {
            records.push(bytes.to_vec());
            Ok(())
        })
        .unwrap();
        drop(lanes);
        drop(control);
        (records, maximum)
    }

    #[test]
    fn merges_complete_transactions_and_preserves_snapshot_cutoff() {
        let directory = Directory::new();
        let (mut control, mut lanes, maximum) =
            ParallelJournal::open(&directory.0, |_| Ok(())).unwrap();
        assert_eq!(maximum, 0);
        append(&mut lanes[0], 1, b"one");
        append(&mut lanes[0], 3, b"three");
        append(&mut lanes[1], 2, b"two");
        append(&mut lanes[1], 4, b"four");
        drop(lanes);
        drop(control);
        let (records, maximum) = recovered(&directory.0);
        assert_eq!(maximum, 4);
        assert_eq!(
            records,
            [
                b"one".to_vec(),
                b"two".to_vec(),
                b"three".to_vec(),
                b"four".to_vec()
            ]
        );

        (control, lanes, _) = ParallelJournal::open(&directory.0, |_| Ok(())).unwrap();
        control.checkpoint(4, b"snapshot", &mut lanes).unwrap();
        append(&mut lanes[1], 6, b"six");
        append(&mut lanes[0], 5, b"five");
        drop(lanes);
        drop(control);
        assert_eq!(
            recovered(&directory.0),
            (
                vec![b"snapshot".to_vec(), b"five".to_vec(), b"six".to_vec()],
                6
            )
        );
    }

    #[test]
    fn durable_snapshot_survives_partial_lane_cleanup() {
        for cleared in 0..=LANES {
            let directory = Directory::new();
            let (mut control, mut lanes, _) =
                ParallelJournal::open(&directory.0, |_| Ok(())).unwrap();
            append(&mut lanes[0], 1, b"old-one");
            append(&mut lanes[1], 2, b"old-two");
            control
                .control
                .checkpoint(&encode_control(control.identity, 2, b"snapshot"))
                .unwrap();
            for (lane, journal) in lanes.iter_mut().enumerate().take(cleared) {
                journal
                    .checkpoint(&encode_lane_header(control.identity, lane, 2))
                    .unwrap();
            }
            // This is exactly the on-disk state after a crash between lane
            // replacements; replay must not overwrite the new snapshot.
            drop(lanes);
            drop(control);
            assert_eq!(recovered(&directory.0), (vec![b"snapshot".to_vec()], 2));
        }
    }

    #[test]
    fn duplicate_global_sequence_is_rejected_even_below_snapshot() {
        let directory = Directory::new();
        let (mut control, mut lanes, _) = ParallelJournal::open(&directory.0, |_| Ok(())).unwrap();
        append(&mut lanes[0], 1, b"first");
        append(&mut lanes[1], 1, b"duplicate");
        control
            .control
            .checkpoint(&encode_control(control.identity, 2, b"snapshot"))
            .unwrap();
        drop(lanes);
        drop(control);
        assert!(ParallelJournal::open(&directory.0, |_| Ok(())).is_err());
    }

    #[test]
    fn lane_sequence_must_be_strictly_increasing() {
        let directory = Directory::new();
        let (control, mut lanes, _) = ParallelJournal::open(&directory.0, |_| Ok(())).unwrap();
        append(&mut lanes[0], 2, b"two");
        append(&mut lanes[0], 1, b"backwards");
        drop(lanes);
        drop(control);
        assert!(ParallelJournal::open(&directory.0, |_| Ok(())).is_err());
    }

    #[test]
    fn missing_lane_is_not_recreated() {
        let directory = Directory::new();
        drop(ParallelJournal::open(&directory.0, |_| Ok(())).unwrap());
        let missing = lane_path(&directory.0, 1).join("state.wal");
        fs::remove_file(&missing).unwrap();
        assert!(ParallelJournal::open(&directory.0, |_| Ok(())).is_err());
        assert!(!missing.exists());
    }

    #[test]
    fn swapped_or_foreign_lanes_are_rejected() {
        let directory = Directory::new();
        drop(ParallelJournal::open(&directory.0, |_| Ok(())).unwrap());
        let a = lane_path(&directory.0, 0);
        let b = lane_path(&directory.0, 1);
        let temp = directory.0.join("lane-swap");
        fs::rename(&a, &temp).unwrap();
        fs::rename(&b, &a).unwrap();
        fs::rename(&temp, &b).unwrap();
        assert!(ParallelJournal::open(&directory.0, |_| Ok(())).is_err());

        let other = Directory::new();
        drop(ParallelJournal::open(&other.0, |_| Ok(())).unwrap());
        fs::copy(
            lane_path(&other.0, 0).join("state.wal"),
            lane_path(&directory.0, 0).join("state.wal"),
        )
        .unwrap();
        assert!(ParallelJournal::open(&directory.0, |_| Ok(())).is_err());
    }

    #[test]
    fn unacknowledged_initialization_can_resume_without_erasing_data() {
        let directory = Directory::new();
        let control = Journal::open(&directory.0, |_| Ok(())).unwrap();
        let mut lane = Journal::open(&lane_path(&directory.0, 0), |_| Ok(())).unwrap();
        lane.append_batch(std::iter::once(
            encode_lane_header([7; 16], 0, 0).as_slice(),
        ))
        .unwrap();
        drop(lane);
        drop(control);
        assert_eq!(recovered(&directory.0), (Vec::new(), 0));

        let unsafe_directory = Directory::new();
        let control = Journal::open(&unsafe_directory.0, |_| Ok(())).unwrap();
        let mut lane = Journal::open(&lane_path(&unsafe_directory.0, 0), |_| Ok(())).unwrap();
        lane.append_batch(std::iter::once(
            encode_lane_header([9; 16], 0, 0).as_slice(),
        ))
        .unwrap();
        append(&mut lane, 1, b"existing");
        drop(lane);
        drop(control);
        let path = lane_path(&unsafe_directory.0, 0).join("state.wal");
        let before = fs::read(&path).unwrap();
        assert!(ParallelJournal::open(&unsafe_directory.0, |_| Ok(())).is_err());
        assert_eq!(fs::read(path).unwrap(), before);
    }

    #[test]
    fn incomplete_tail_is_repaired_but_complete_crc_error_is_not_ignored() {
        let directory = Directory::new();
        let (control, mut lanes, _) = ParallelJournal::open(&directory.0, |_| Ok(())).unwrap();
        append(&mut lanes[0], 1, b"acknowledged");
        drop(lanes);
        drop(control);
        let path = lane_path(&directory.0, 0).join("state.wal");
        let before = fs::read(&path).unwrap();
        OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(&[1, 2, 3])
            .unwrap();
        assert_eq!(recovered(&directory.0), (vec![b"acknowledged".to_vec()], 1));
        assert_eq!(fs::read(&path).unwrap(), before);
        let mut corrupt = before;
        let end = corrupt.len() - 1;
        corrupt[end] ^= 1;
        fs::write(&path, corrupt).unwrap();
        assert!(ParallelJournal::open(&directory.0, |_| Ok(())).is_err());
    }

    #[test]
    fn legacy_and_parallel_payloads_are_not_silently_interchanged() {
        let legacy = Directory::new();
        let mut journal = Journal::open(&legacy.0, |_| Ok(())).unwrap();
        journal.append_batch(std::iter::once(&[0][..])).unwrap();
        drop(journal);
        assert!(ParallelJournal::open(&legacy.0, |_| Ok(())).is_err());

        let parallel = Directory::new();
        drop(ParallelJournal::open(&parallel.0, |_| Ok(())).unwrap());
        assert!(crate::DurableStore::<u64, u64>::open(&parallel.0).is_err());
    }
}
