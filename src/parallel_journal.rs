//! Parallel complete-transaction journals. A durable stamp names a sequence
//! in a particular process opening. Numeric sequences alone can be reused
//! after restoring an older directory.
use crate::journal::{FrameReader, Journal};
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};

pub(crate) const LANES: usize = 4;
const STAMP_BYTES: usize = 24;
const TRAILER: usize = (LANES + 1) * STAMP_BYTES;

type Identity = [u8; 16];
type Frames = FrameReader<BufReader<File>>;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Stamp {
    pub(crate) sequence: u64,
    pub(crate) epoch: Identity,
}

impl Stamp {
    fn encode(self) -> [u8; STAMP_BYTES] {
        let mut bytes = [0; STAMP_BYTES];
        bytes[..8].copy_from_slice(&self.sequence.to_le_bytes());
        bytes[8..].copy_from_slice(&self.epoch);
        bytes
    }

    fn decode(bytes: &[u8]) -> io::Result<Self> {
        let sequence = u64::from_le_bytes(bytes[..8].try_into().unwrap());
        let epoch = bytes[8..STAMP_BYTES].try_into().unwrap();
        if (sequence == 0) != (epoch == [0; 16]) {
            return Err(invalid("invalid journal stamp"));
        }
        Ok(Self { sequence, epoch })
    }
}

pub(crate) fn append_trailer(bytes: &mut Vec<u8>, prior: [Stamp; LANES], current: Stamp) {
    bytes.reserve(TRAILER);
    for required in prior {
        bytes.extend_from_slice(&required.encode());
    }
    bytes.extend_from_slice(&current.encode());
}

// A legacy single-WAL decoder sees a Postcard empty Vec with trailing bytes.
pub(crate) const CONTROL_MAGIC: &[u8; 8] = b"\0NZPRT03";
#[cfg(feature = "command-aof")]
pub(crate) const COMMAND_MAGIC: &[u8; 8] = b"\0NZPCMD1";
const LANE_MAGIC: &[u8; 8] = b"\0NZPLN03";
const CONTROL_HEADER: usize = 32 + STAMP_BYTES;
const LANE_HEADER: usize = CONTROL_HEADER + 8;

struct Control {
    identity: Identity,
    cutoff: Stamp,
    snapshot: Vec<u8>,
}

pub(crate) struct ParallelJournal {
    control: Journal,
    identity: Identity,
    magic: &'static [u8; 8],
    minimum_cutoff: u64,
    pub(crate) recovered_tails: [Stamp; LANES],
    pub(crate) recovered_cutoff: Stamp,
}

impl ParallelJournal {
    #[cfg(test)]
    pub(crate) fn open(
        directory: &Path,
        replay: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<(Self, [Journal; LANES], u64)> {
        Self::open_format(directory, CONTROL_MAGIC, replay)
    }

    pub(crate) fn open_format(
        directory: &Path,
        magic: &'static [u8; 8],
        mut replay: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<(Self, [Journal; LANES], u64)> {
        if !directory.join("state.wal").try_exists()? {
            for lane in 0..LANES {
                if lane_path(directory, lane).try_exists()? {
                    return Err(invalid("parallel journal is missing its control file"));
                }
            }
        }
        let mut recovered_control = None;
        let (mut control, control_end) = Journal::inspect(directory, |bytes| {
            if recovered_control.is_some() {
                return Err(invalid("parallel control contains multiple records"));
            }
            recovered_control = Some(decode_control(bytes, magic)?);
            Ok(())
        })?;
        let initializing = recovered_control.is_none();
        let cutoff = recovered_control
            .as_ref()
            .map_or(Stamp::default(), |root| root.cutoff);
        if !initializing {
            for lane in 0..LANES {
                if !lane_path(directory, lane).join("state.wal").is_file() {
                    return Err(invalid("parallel journal is missing a required lane"));
                }
            }
        }

        let mut identities = [None; LANES];
        let mut bases = [Stamp::default(); LANES];
        let mut opened = Vec::with_capacity(LANES);
        let mut readers = Vec::with_capacity(LANES);
        for lane in 0..LANES {
            let (journal, _) = Journal::lock_open(&lane_path(directory, lane))?;
            let mut reader = journal.frames()?;
            match reader.next()? {
                Some(bytes) => {
                    let (identity, base) = decode_lane_header(bytes, lane)?;
                    if base.sequence > cutoff.sequence
                        || (base.sequence == cutoff.sequence && base != cutoff)
                    {
                        return Err(invalid("parallel lane disagrees with its control snapshot"));
                    }
                    identities[lane] = Some(identity);
                    bases[lane] = base;
                }
                None if !initializing => {
                    return Err(invalid("parallel lane has no identity header"));
                }
                None => {}
            }
            opened.push(journal);
            readers.push(reader);
        }
        let mut lanes: [Journal; LANES] = opened.try_into().unwrap_or_else(|_| unreachable!());

        let identity = match recovered_control
            .as_ref()
            .map(|root| root.identity)
            .or_else(|| identities.into_iter().flatten().next())
        {
            Some(identity) => identity,
            None => new_identity()?,
        };
        if identities
            .iter()
            .flatten()
            .any(|existing| *existing != identity)
        {
            return Err(invalid("parallel journal database identities do not match"));
        }

        let tails = if initializing {
            for reader in &mut readers {
                if reader.next()?.is_some() {
                    return Err(invalid(
                        "uninitialized parallel directory already contains lane data",
                    ));
                }
            }
            bases
        } else {
            // Resolve every named cross-lane predecessor, not merely the last
            // number on each lane. Complete all format checks before invoking
            // a user decoder or truncating an unfinished suffix.
            validate(&mut readers, bases, cutoff)?
        };
        let ends: [u64; LANES] = std::array::from_fn(|lane| readers[lane].valid_end());
        drop(readers);

        if initializing {
            control.finish_open(control_end)?;
            for (journal, end) in lanes.iter_mut().zip(ends) {
                journal.finish_open(end)?;
            }
            for (lane, journal) in lanes.iter_mut().enumerate() {
                if identities[lane].is_none() {
                    let header = encode_lane_header(identity, lane, Stamp::default());
                    journal.append_batch(std::iter::once(header.as_slice()))?;
                }
            }
            control.checkpoint(&encode_control(magic, identity, Stamp::default(), &[]))?;
            return Ok((
                Self {
                    control,
                    identity,
                    magic,
                    minimum_cutoff: 0,
                    recovered_tails: tails,
                    recovered_cutoff: cutoff,
                },
                lanes,
                0,
            ));
        }

        let root = recovered_control.unwrap();
        if !root.snapshot.is_empty() {
            replay(&root.snapshot)?;
        }
        drop(root);
        let mut readers = Vec::with_capacity(LANES);
        for (lane, journal) in lanes.iter().enumerate() {
            let mut reader = journal.frames()?;
            check_cursor_header(&mut reader, identity, lane, bases[lane])?;
            readers.push(reader);
        }
        ordered(&mut readers, |_, record| {
            if record.stamp.sequence > cutoff.sequence {
                replay(record.payload)?;
            }
            Ok(())
        })?;
        drop(readers);
        // A structurally complete frame can still fail decoding under the
        // application schema. Match the serial journal's repair boundary.
        control.finish_open(control_end)?;
        for (journal, end) in lanes.iter_mut().zip(ends) {
            journal.finish_open(end)?;
        }
        let maximum = tails
            .iter()
            .map(|stamp| stamp.sequence)
            .fold(cutoff.sequence, u64::max);
        Ok((
            Self {
                control,
                identity,
                magic,
                minimum_cutoff: maximum,
                recovered_tails: tails,
                recovered_cutoff: cutoff,
            },
            lanes,
            maximum,
        ))
    }

    /// A checkpoint consumes a new sequence, including a repeated checkpoint
    /// with no writes. Old lane markers can therefore survive interrupted cleanup.
    pub(crate) fn checkpoint<'a>(
        &mut self,
        cutoff: Stamp,
        payload: &[u8],
        lanes: impl IntoIterator<Item = &'a mut Journal>,
    ) -> io::Result<()> {
        if cutoff.sequence <= self.minimum_cutoff || payload.is_empty() {
            return Err(invalid("invalid parallel snapshot cutoff or payload"));
        }
        self.control
            .checkpoint(&encode_control(self.magic, self.identity, cutoff, payload))?;
        self.minimum_cutoff = cutoff.sequence;
        for (lane, journal) in lanes.into_iter().enumerate() {
            journal.checkpoint(&encode_lane_header(self.identity, lane, cutoff))?;
        }
        Ok(())
    }
}

fn validate(
    readers: &mut [Frames],
    mut tails: [Stamp; LANES],
    cutoff: Stamp,
) -> io::Result<[Stamp; LANES]> {
    let mut history: [Vec<Stamp>; LANES] = std::array::from_fn(|_| Vec::new());
    ordered(readers, |owner, record| {
        if record.prior[owner] != tails[owner] {
            return Err(invalid("broken local journal stamp link"));
        }
        tails[owner] = record.stamp;
        if record.stamp.sequence <= cutoff.sequence {
            return Ok(());
        }
        for (lane, required) in record.prior.into_iter().enumerate() {
            if lane == owner {
                // The physical predecessor can be older than the authority
                // when a crash interrupted lane cleanup.
                continue;
            }
            if required == cutoff {
                continue;
            }
            let accepted = required.sequence > cutoff.sequence
                && history[lane]
                    .binary_search_by_key(&required.sequence, |stamp| stamp.sequence)
                    .is_ok_and(|index| history[lane][index] == required);
            if !accepted {
                return Err(invalid("missing or different durable predecessor"));
            }
        }
        // Every required sequence is older than this record. Because the
        // merge visits increasing sequences, any exact predecessor is already indexed.
        history[owner].try_reserve(1).map_err(io::Error::other)?;
        history[owner].push(record.stamp);
        Ok(())
    })?;
    Ok(tails)
}

fn ordered(
    readers: &mut [Frames],
    mut visit: impl FnMut(usize, Record<'_>) -> io::Result<()>,
) -> io::Result<()> {
    let mut pending = [None; LANES];
    for (slot, reader) in pending.iter_mut().zip(readers.iter_mut()) {
        *slot = next_sequence(reader)?;
    }
    let mut previous = 0;
    while let Some((sequence, lane)) = pending
        .iter()
        .enumerate()
        .filter_map(|(lane, sequence)| sequence.map(|s| (s, lane)))
        .min()
    {
        if sequence <= previous {
            return Err(invalid("duplicate or unordered global journal sequence"));
        }
        previous = sequence;
        visit(lane, decode_record(readers[lane].payload())?)?;
        pending[lane] = next_sequence(&mut readers[lane])?;
    }
    Ok(())
}

fn lane_path(directory: &Path, lane: usize) -> PathBuf {
    directory.join(format!("lane-{lane}"))
}

pub(crate) fn new_identity() -> io::Result<Identity> {
    loop {
        let mut identity = [0; 16];
        // Sample the OS directly so forked copies do not inherit a user's
        // thread-local random state for subsequent openings.
        getrandom::fill(&mut identity).map_err(io::Error::other)?;
        if identity != [0; 16] {
            return Ok(identity);
        }
    }
}

fn encode_control(magic: &[u8; 8], identity: Identity, cutoff: Stamp, payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(CONTROL_HEADER + payload.len());
    bytes.extend_from_slice(magic);
    bytes.extend_from_slice(&identity);
    bytes.extend_from_slice(&(LANES as u64).to_le_bytes());
    bytes.extend_from_slice(&cutoff.encode());
    bytes.extend_from_slice(payload);
    bytes
}

fn decode_control(bytes: &[u8], magic: &[u8; 8]) -> io::Result<Control> {
    if bytes.len() < CONTROL_HEADER || &bytes[..8] != magic {
        return Err(invalid("not a v3 parallel journal"));
    }
    if u64::from_le_bytes(bytes[24..32].try_into().unwrap()) != LANES as u64 {
        return Err(invalid("unsupported parallel lane count"));
    }
    let cutoff = Stamp::decode(&bytes[32..CONTROL_HEADER])?;
    if cutoff.sequence != 0 && bytes.len() == CONTROL_HEADER {
        return Err(invalid("parallel cutoff has no snapshot"));
    }
    Ok(Control {
        identity: bytes[8..24].try_into().unwrap(),
        cutoff,
        snapshot: bytes[CONTROL_HEADER..].to_vec(),
    })
}

fn encode_lane_header(identity: Identity, lane: usize, cutoff: Stamp) -> [u8; LANE_HEADER] {
    let mut bytes = [0; LANE_HEADER];
    bytes[..8].copy_from_slice(LANE_MAGIC);
    bytes[8..24].copy_from_slice(&identity);
    bytes[24..32].copy_from_slice(&(lane as u64).to_le_bytes());
    bytes[32..CONTROL_HEADER].copy_from_slice(&cutoff.encode());
    // A second header is not a valid transaction.
    bytes
}

fn decode_lane_header(bytes: &[u8], lane: usize) -> io::Result<(Identity, Stamp)> {
    if bytes.len() != LANE_HEADER
        || &bytes[..8] != LANE_MAGIC
        || u64::from_le_bytes(bytes[24..32].try_into().unwrap()) != lane as u64
        || bytes[CONTROL_HEADER..] != [0; 8]
    {
        return Err(invalid("invalid parallel lane identity header"));
    }
    Ok((
        bytes[8..24].try_into().unwrap(),
        Stamp::decode(&bytes[32..CONTROL_HEADER])?,
    ))
}

fn check_cursor_header<R: Read>(
    reader: &mut FrameReader<R>,
    identity: Identity,
    lane: usize,
    cutoff: Stamp,
) -> io::Result<()> {
    let header = reader
        .next()?
        .ok_or_else(|| invalid("parallel lane has no identity header"))?;
    if decode_lane_header(header, lane)? != (identity, cutoff) {
        return Err(invalid("parallel lane identity changed during recovery"));
    }
    Ok(())
}

struct Record<'a> {
    stamp: Stamp,
    prior: [Stamp; LANES],
    payload: &'a [u8],
}

fn decode_record(bytes: &[u8]) -> io::Result<Record<'_>> {
    let payload_end = bytes
        .len()
        .checked_sub(TRAILER)
        .ok_or_else(|| invalid("parallel transaction has no durable witnesses"))?;
    let (payload, stamps) = bytes.split_at(payload_end);
    let stamp = Stamp::decode(&stamps[LANES * STAMP_BYTES..])?;
    if stamp.sequence == 0 {
        return Err(invalid(
            "zero is reserved for parallel lane identity headers",
        ));
    }
    let mut prior = [Stamp::default(); LANES];
    let (fields, _) = stamps.as_chunks::<STAMP_BYTES>();
    for (link, field) in prior.iter_mut().zip(fields) {
        *link = Stamp::decode(field)?;
        if link.sequence >= stamp.sequence {
            return Err(invalid("journal refers to a future sequence"));
        }
    }
    Ok(Record {
        stamp,
        prior,
        payload,
    })
}

fn next_sequence<R: Read>(reader: &mut FrameReader<R>) -> io::Result<Option<u64>> {
    reader
        .next()?
        .map(|bytes| decode_record(bytes).map(|r| r.stamp.sequence))
        .transpose()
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

    fn stamp(sequence: u64) -> Stamp {
        Stamp {
            sequence,
            epoch: [1; 16],
        }
    }

    fn append_with(lane: &mut Journal, current: Stamp, prior: [Stamp; LANES], payload: &[u8]) {
        let mut bytes = payload.to_vec();
        append_trailer(&mut bytes, prior, current);
        lane.append_batch(std::iter::once(bytes.as_slice()))
            .unwrap();
    }

    fn append(lane: &mut Journal, sequence: u64, payload: &[u8]) {
        let mut reader = lane.frames().unwrap();
        let header = reader.next().unwrap().unwrap();
        let id = u64::from_le_bytes(header[24..32].try_into().unwrap()) as usize;
        let (_, base) = decode_lane_header(header, id).unwrap();
        let mut last = base;
        while let Some(bytes) = reader.next().unwrap() {
            last = decode_record(bytes).unwrap().stamp;
        }
        let mut prior = [base; LANES];
        prior[id] = last;
        append_with(lane, stamp(sequence), prior, payload);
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
        control
            .checkpoint(stamp(5), b"snapshot", &mut lanes)
            .unwrap();
        append(&mut lanes[1], 7, b"seven");
        append(&mut lanes[0], 6, b"six");
        drop(lanes);
        drop(control);
        assert_eq!(
            recovered(&directory.0),
            (
                vec![b"snapshot".to_vec(), b"six".to_vec(), b"seven".to_vec()],
                7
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
                .checkpoint(&encode_control(
                    control.magic,
                    control.identity,
                    stamp(3),
                    b"snapshot",
                ))
                .unwrap();
            for (lane, journal) in lanes.iter_mut().enumerate().take(cleared) {
                journal
                    .checkpoint(&encode_lane_header(control.identity, lane, stamp(3)))
                    .unwrap();
            }
            // This is exactly the on-disk state after a crash between lane
            // replacements; replay must not overwrite the new snapshot.
            drop(lanes);
            drop(control);
            assert_eq!(recovered(&directory.0), (vec![b"snapshot".to_vec()], 3));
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
            .checkpoint(&encode_control(
                control.magic,
                control.identity,
                stamp(2),
                b"snapshot",
            ))
            .unwrap();
        drop(lanes);
        drop(control);
        let mut replays = 0;
        assert!(
            ParallelJournal::open(&directory.0, |_| {
                replays += 1;
                Ok(())
            })
            .is_err()
        );
        assert_eq!(replays, 0);
    }

    #[test]
    fn valid_frames_from_a_fork_fail_before_replay_or_tail_repair() {
        let directory = Directory::new();
        let path = lane_path(&directory.0, 0).join("state.wal");
        let (control, mut lanes, _) = ParallelJournal::open(&directory.0, |_| Ok(())).unwrap();
        let original = fs::read(&path).unwrap();
        append(&mut lanes[0], 1, b"old A");
        drop(lanes);
        drop(control);
        let older_fork = fs::read(&path).unwrap();
        fs::write(&path, original).unwrap();

        let (control, mut lanes, _) = ParallelJournal::open(&directory.0, |_| Ok(())).unwrap();
        let new_a = Stamp {
            sequence: 1,
            epoch: [2; 16],
        };
        append_with(&mut lanes[0], new_a, [Stamp::default(); LANES], b"new A");
        let mut prior = [Stamp::default(); LANES];
        prior[0] = new_a;
        append_with(&mut lanes[1], stamp(2), prior, b"depends on new A");
        drop(lanes);
        drop(control);
        let accepted = fs::read(&path).unwrap();
        assert_eq!(
            recovered(&directory.0).0,
            [b"new A".to_vec(), b"depends on new A".to_vec()]
        );

        for incompatible in [older_fork, accepted[..accepted.len() - 1].to_vec()] {
            fs::write(&path, &incompatible).unwrap();
            let mut replays = 0;
            let result = ParallelJournal::open(&directory.0, |_| {
                replays += 1;
                Ok(())
            });
            assert_eq!(result.err().unwrap().kind(), io::ErrorKind::InvalidData);
            assert_eq!(replays, 0);
            assert_eq!(fs::read(&path).unwrap(), incompatible);
        }
    }

    #[test]
    fn a_newer_tail_is_not_evidence_of_a_missing_named_predecessor() {
        let directory = Directory::new();
        let (control, mut lanes, _) = ParallelJournal::open(&directory.0, |_| Ok(())).unwrap();
        append(&mut lanes[0], 1, b"first");
        append(&mut lanes[0], 3, b"last");
        let mut prior = [Stamp::default(); LANES];
        prior[0] = stamp(2);
        append_with(
            &mut lanes[1],
            stamp(4),
            prior,
            b"requires exact sequence two",
        );
        drop(lanes);
        drop(control);
        let result =
            ParallelJournal::open(&directory.0, |_| panic!("invalid store reached a decoder"));
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn failed_replay_does_not_repair_another_lane() {
        let directory = Directory::new();
        let (control, mut lanes, _) = ParallelJournal::open(&directory.0, |_| Ok(())).unwrap();
        append(
            &mut lanes[0],
            1,
            b"physically complete but invalid application payload",
        );
        drop(lanes);
        drop(control);

        let path = lane_path(&directory.0, 1).join("state.wal");
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend_from_slice(b"torn");
        fs::write(&path, &bytes).unwrap();
        let result = ParallelJournal::open(&directory.0, |_| Err(invalid("schema rejection")));
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&path).unwrap(), bytes);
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
            encode_lane_header([7; 16], 0, Stamp::default()).as_slice(),
        ))
        .unwrap();
        drop(lane);
        drop(control);
        assert_eq!(recovered(&directory.0), (Vec::new(), 0));

        let unsafe_directory = Directory::new();
        let control = Journal::open(&unsafe_directory.0, |_| Ok(())).unwrap();
        let mut lane = Journal::open(&lane_path(&unsafe_directory.0, 0), |_| Ok(())).unwrap();
        lane.append_batch(std::iter::once(
            encode_lane_header([9; 16], 0, Stamp::default()).as_slice(),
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
