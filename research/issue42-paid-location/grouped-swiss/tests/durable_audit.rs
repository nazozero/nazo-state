#![cfg(feature = "persistence")]
//! Adapted from frozen C4 real-file recovery/codec controls.
//! Arena-specific origin/reuse checks are appended below. No power-loss claim.
use integrated_grouped_swiss::{Change, DurableStore};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let id = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "nazo-round5-direct-durable-audit-{}-{id}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn wal(&self) -> PathBuf {
        self.0.join("state.wal")
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

// Explicit independent fixture for the declared current wire format. It models
// a valid historical writer, with renewal accepted before the original deadline.
#[derive(Serialize, Deserialize)]
enum WireOp {
    Put {
        key: u64,
        payload: Vec<u8>,
        deadline: Option<u64>,
    },
    Renew {
        key: u64,
        origin: u64,
        deadline: Option<u64>,
    },
    Delete {
        key: u64,
    },
}
#[derive(Serialize, Deserialize)]
struct WireFrame {
    schema: u64,
    tx: u64,
    ops: Vec<WireOp>,
}

fn write_frames(path: &Path, frames: &[Vec<u8>]) {
    let mut file = File::create(path).unwrap();
    file.write_all(b"NZSTATE1").unwrap();
    for frame in frames {
        let length = frame.len() as u64;
        file.write_all(&length.to_le_bytes()).unwrap();
        file.write_all(&(!length).to_le_bytes()).unwrap();
        file.write_all(&crc32fast::hash(frame).to_le_bytes())
            .unwrap();
        file.write_all(frame).unwrap();
    }
    file.sync_all().unwrap();
}

fn boundaries(bytes: &[u8]) -> Vec<usize> {
    assert_eq!(&bytes[..8], b"NZSTATE1");
    let mut position = 8;
    let mut result = vec![position];
    while position < bytes.len() {
        let length = u64::from_le_bytes(bytes[position..position + 8].try_into().unwrap());
        let inverse = u64::from_le_bytes(bytes[position + 8..position + 16].try_into().unwrap());
        assert_eq!(length, !inverse);
        let end = position + 20 + usize::try_from(length).unwrap();
        let checksum = u32::from_le_bytes(bytes[position + 16..position + 20].try_into().unwrap());
        assert_eq!(crc32fast::hash(&bytes[position + 20..end]), checksum);
        position = end;
        result.push(position);
    }
    result
}

#[test]
fn historical_renewal_outlives_original_deadline_without_resurrecting_replaced_value() {
    let dir = Directory::new();
    let wall = u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    )
    .unwrap();
    let original_deadline = wall - 1_000_000_000;
    let frame = |tx, ops| {
        postcard::to_stdvec(&WireFrame {
            schema: 0x524f_554e_4435_4c43,
            tx,
            ops,
        })
        .unwrap()
    };
    let put = |key, value: u64, deadline| WireOp::Put {
        key,
        payload: postcard::to_stdvec(&value).unwrap(),
        deadline,
    };
    write_frames(
        &dir.wal(),
        &[
            frame(
                1,
                vec![put(1, 42, Some(original_deadline)), put(2, 99, None)],
            ),
            frame(
                2,
                vec![
                    WireOp::Renew {
                        key: 1,
                        origin: 1,
                        deadline: None,
                    },
                    put(2, 100, Some(original_deadline)),
                ],
            ),
        ],
    );
    {
        let store = DurableStore::<u64, u64>::open_with_shards(&dir.0, 1).unwrap();
        assert_eq!(store.read(&1, |v| v.copied()).unwrap(), Some(42));
        assert_eq!(store.read(&2, |v| v.copied()).unwrap(), None);
        assert!(store.renew(1, None).unwrap());
        assert_eq!(store.insert(1, 43).unwrap(), Some(42));
    }
    let reopened = DurableStore::<u64, u64>::open_with_shards(&dir.0, 1).unwrap();
    assert_eq!(reopened.read(&1, |v| v.copied()).unwrap(), Some(43));
    assert_eq!(reopened.read(&2, |v| v.copied()).unwrap(), None);
}

#[test]
fn every_final_frame_byte_cut_replays_an_atomic_prefix_and_can_continue() {
    let source = Directory::new();
    {
        let store = DurableStore::<u64, u64>::open_with_shards(&source.0, 2).unwrap();
        store.insert(1, 10).unwrap();
        store.insert(2, 20).unwrap();
        store
            .transaction([1, 2], |_| ([Change::set(11), Change::set(21)], ()))
            .unwrap();
    }
    let bytes = fs::read(source.wal()).unwrap();
    let boundaries = boundaries(&bytes);
    assert_eq!(boundaries.len(), 4);
    let start = boundaries[2];
    let end = boundaries[3];
    for cut in start..=end {
        let dir = Directory::new();
        fs::write(dir.wal(), &bytes[..cut]).unwrap();
        let store = DurableStore::<u64, u64>::open_with_shards(&dir.0, 2).unwrap();
        let observed = store
            .transaction([1, 2], |entries| {
                (
                    [Change::Keep, Change::Keep],
                    entries.map(|entry| *entry.unwrap().value),
                )
            })
            .unwrap();
        assert_eq!(observed, if cut == end { [11, 21] } else { [10, 20] });
        assert_eq!(
            fs::metadata(dir.wal()).unwrap().len() as usize,
            if cut == end { end } else { start }
        );
        assert!(store.renew(1, None).unwrap());
        store
            .transaction([1, 2], |_| ([Change::set(12), Change::set(22)], ()))
            .unwrap();
        drop(store);
        let reopened = DurableStore::<u64, u64>::open_with_shards(&dir.0, 2).unwrap();
        assert_eq!(reopened.read(&1, |v| v.copied()).unwrap(), Some(12));
        assert_eq!(reopened.read(&2, |v| v.copied()).unwrap(), Some(22));
    }
    eprintln!("complete_or_torn_final_frame_cuts={}", end - start + 1);
}

#[test]
fn complete_checksum_damage_is_rejected_without_truncating_the_log() {
    let dir = Directory::new();
    {
        let store = DurableStore::<u64, u64>::open_with_shards(&dir.0, 1).unwrap();
        store.insert(1, 10).unwrap();
        store.insert(2, 20).unwrap();
    }
    let mut bytes = fs::read(dir.wal()).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0x80;
    fs::write(dir.wal(), &bytes).unwrap();
    let error = match DurableStore::<u64, u64>::open_with_shards(&dir.0, 1) {
        Ok(_) => panic!("corrupt complete frame was accepted"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(fs::read(dir.wal()).unwrap(), bytes);
}

static SERIALIZATIONS: AtomicUsize = AtomicUsize::new(0);
static DESERIALIZATIONS: AtomicUsize = AtomicUsize::new(0);

struct Counted(u64);
impl Serialize for Counted {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        SERIALIZATIONS.fetch_add(1, Ordering::SeqCst);
        self.0.serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for Counted {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        DESERIALIZATIONS.fetch_add(1, Ordering::SeqCst);
        u64::deserialize(deserializer).map(Self)
    }
}

#[test]
fn native_renewal_encodes_no_value_and_recovery_decodes_only_final_live_origins() {
    let dir = Directory::new();
    {
        let store = DurableStore::<u64, Counted>::open_with_shards(&dir.0, 1).unwrap();
        store.insert(1, Counted(10)).unwrap();
        let before = SERIALIZATIONS.load(Ordering::SeqCst);
        assert!(store.renew(1, None).unwrap());
        store
            .transaction([1, 2], |_| ([Change::Renew(None), Change::Keep], ()))
            .unwrap();
        assert_eq!(SERIALIZATIONS.load(Ordering::SeqCst), before);
        store.insert(1, Counted(11)).unwrap();
        store.insert(2, Counted(20)).unwrap();
        store.remove(2).unwrap();
        store
            .insert_until(3, Counted(30), Instant::now() - Duration::from_secs(1))
            .unwrap();
    }
    let before = DESERIALIZATIONS.load(Ordering::SeqCst);
    let store = DurableStore::<u64, Counted>::open_with_shards(&dir.0, 1).unwrap();
    assert_eq!(DESERIALIZATIONS.load(Ordering::SeqCst) - before, 1);
    assert_eq!(store.read(&1, |v| v.map(|v| v.0)).unwrap(), Some(11));
    assert_eq!(store.read(&2, |v| v.map(|v| v.0)).unwrap(), None);
    assert_eq!(store.read(&3, |v| v.map(|v| v.0)).unwrap(), None);
}

struct MayFail(u64);
impl Serialize for MayFail {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0 == 999 {
            return Err(serde::ser::Error::custom("intentional codec failure"));
        }
        self.0.serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for MayFail {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        u64::deserialize(deserializer).map(Self)
    }
}

#[test]
fn codec_failure_preserves_whole_transaction_and_does_not_poison_healthy_io() {
    let dir = Directory::new();
    {
        let store = DurableStore::<u64, MayFail>::open_with_shards(&dir.0, 1).unwrap();
        store.insert(1, MayFail(10)).unwrap();
        store.insert(2, MayFail(20)).unwrap();
        let bytes_before = fs::metadata(dir.wal()).unwrap().len();
        let calls = AtomicUsize::new(0);
        assert!(
            store
                .transaction([1, 2], |_| {
                    calls.fetch_add(1, Ordering::Relaxed);
                    ([Change::set(MayFail(11)), Change::set(MayFail(999))], ())
                })
                .is_err()
        );
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(fs::metadata(dir.wal()).unwrap().len(), bytes_before);
        assert_eq!(store.read(&1, |v| v.map(|v| v.0)).unwrap(), Some(10));
        assert_eq!(store.read(&2, |v| v.map(|v| v.0)).unwrap(), Some(20));
        store
            .transaction([1, 2], |_| {
                ([Change::set(MayFail(11)), Change::set(MayFail(21))], ())
            })
            .unwrap();
    }
    let reopened = DurableStore::<u64, MayFail>::open_with_shards(&dir.0, 1).unwrap();
    assert_eq!(reopened.read(&1, |v| v.map(|v| v.0)).unwrap(), Some(11));
    assert_eq!(reopened.read(&2, |v| v.map(|v| v.0)).unwrap(), Some(21));
}

static GATE_SERIALIZATIONS: AtomicUsize = AtomicUsize::new(0);
static GATE_DESERIALIZATIONS: AtomicUsize = AtomicUsize::new(0);

struct GatePayload(u64); // No Clone implementation.
impl Serialize for GatePayload {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        GATE_SERIALIZATIONS.fetch_add(1, Ordering::SeqCst);
        self.0.serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for GatePayload {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        GATE_DESERIALIZATIONS.fetch_add(1, Ordering::SeqCst);
        u64::deserialize(deserializer).map(Self)
    }
}

fn exercise_gate_recovery<const H: usize>() {
    let dir = Directory::new();
    let wall = u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    )
    .unwrap();
    let expired = wall - 1_000_000_000;
    let frame = |tx, ops| {
        postcard::to_stdvec(&WireFrame {
            schema: 0x524f_554e_4435_4c43,
            tx,
            ops,
        })
        .unwrap()
    };
    let put = |key, value: u64, deadline| WireOp::Put {
        key,
        payload: postcard::to_stdvec(&value).unwrap(),
        deadline,
    };
    // A valid historical renewal happened before the first deadline. Its
    // payload origin must survive recovery after that original deadline.
    write_frames(
        &dir.wal(),
        &[
            frame(1, vec![put(1, 10, Some(expired)), put(2, 20, None)]),
            frame(
                2,
                vec![WireOp::Renew {
                    key: 1,
                    origin: 1,
                    deadline: None,
                }],
            ),
            frame(3, vec![put(2, 21, Some(expired))]),
        ],
    );
    let decoded = GATE_DESERIALIZATIONS.load(Ordering::SeqCst);
    {
        let store = DurableStore::<u64, GatePayload, H>::open_with_shards(&dir.0, 1).unwrap();
        assert_eq!(GATE_DESERIALIZATIONS.load(Ordering::SeqCst) - decoded, 1);
        assert_eq!(store.read(&1, |v| v.map(|v| v.0)).unwrap(), Some(10));
        assert!(store.read(&2, |v| v.is_none()).unwrap());
        let serialized = GATE_SERIALIZATIONS.load(Ordering::SeqCst);
        let future = Instant::now() + Duration::from_secs(86_400);
        let past = Instant::now() - Duration::from_secs(1);
        assert!(store.renew(1, Some(future)).unwrap());
        assert!(store.renew(1, None).unwrap());
        assert_eq!(GATE_SERIALIZATIONS.load(Ordering::SeqCst), serialized);
        let calls = AtomicUsize::new(0);
        store
            .transaction([1, 3], |entries| {
                calls.fetch_add(1, Ordering::SeqCst);
                assert_eq!(entries[0].unwrap().value.0, 10);
                assert!(entries[1].is_none());
                (
                    [Change::Renew(None), Change::until(GatePayload(30), past)],
                    (),
                )
            })
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(GATE_SERIALIZATIONS.load(Ordering::SeqCst) - serialized, 1);
        assert!(!store.renew(3, None).unwrap());
        assert_eq!(store.sweep(1).unwrap().removed, 1);
        store.insert(2, GatePayload(22)).unwrap();
        assert_eq!(store.remove(1).unwrap().unwrap().0, 10);
        assert_eq!(GATE_SERIALIZATIONS.load(Ordering::SeqCst) - serialized, 2);
    }
    let decoded = GATE_DESERIALIZATIONS.load(Ordering::SeqCst);
    let reopened = DurableStore::<u64, GatePayload, H>::open_with_shards(&dir.0, 1).unwrap();
    assert_eq!(GATE_DESERIALIZATIONS.load(Ordering::SeqCst) - decoded, 1);
    assert!(reopened.read(&1, |v| v.is_none()).unwrap());
    assert_eq!(reopened.read(&2, |v| v.map(|v| v.0)).unwrap(), Some(22));
    assert!(reopened.read(&3, |v| v.is_none()).unwrap());
}

#[test]
fn all_expiry_gate_modes_rebuild_from_real_log_without_reencoding_renewed_payloads() {
    exercise_gate_recovery::<16>();
    exercise_gate_recovery::<64>();
    exercise_gate_recovery::<256>();
    exercise_gate_recovery::<1024>();
}

#[derive(Serialize, Deserialize)]
struct OriginValue(u64); // Owned native value, deliberately not Clone.

fn decoded_frames(bytes: &[u8]) -> Vec<WireFrame> {
    boundaries(bytes)
        .windows(2)
        .map(|window| postcard::from_bytes(&bytes[window[0] + 20..window[1]]).unwrap())
        .collect()
}

fn exercise_slot_origin<const H: usize>() {
    let dir = Directory::new();
    {
        let store = DurableStore::<u64, OriginValue, H>::open_with_shards(&dir.0, 1).unwrap();
        store.insert(1, OriginValue(10)).unwrap();
        assert_eq!(store.remove(1).unwrap().unwrap().0, 10);
        store.insert(2, OriginValue(20)).unwrap();
        store.insert(1, OriginValue(11)).unwrap();
        assert!(store.renew(1, None).unwrap());
        assert_eq!(store.remove(2).unwrap().unwrap().0, 20);
        store
            .transaction([1, 2, 3], |entries| {
                assert_eq!(entries[0].unwrap().value.0, 11);
                assert!(entries[1].is_none() && entries[2].is_none());
                (
                    [
                        Change::Renew(None),
                        Change::set(OriginValue(22)),
                        Change::set(OriginValue(33)),
                    ],
                    (),
                )
            })
            .unwrap();
        store
            .transaction([2, 3], |_| ([Change::Renew(None), Change::Renew(None)], ()))
            .unwrap();
        assert_eq!(store.remove(1).unwrap().unwrap().0, 11);
        store.insert(1, OriginValue(111)).unwrap();
        assert!(store.renew(1, None).unwrap());
    }

    let bytes = fs::read(dir.wal()).unwrap();
    let mut frames = decoded_frames(&bytes);
    let mut origins = std::collections::BTreeMap::new();
    let mut births_of_one = Vec::new();
    let mut renewal_count = 0;
    for frame in &frames {
        assert_eq!(frame.schema, 0x524f_554e_4435_4c43);
        for op in &frame.ops {
            match op {
                WireOp::Put { key, .. } => {
                    origins.insert(*key, frame.tx);
                    if *key == 1 {
                        births_of_one.push(frame.tx);
                    }
                }
                WireOp::Renew { key, origin, .. } => {
                    assert_eq!(origins.get(key), Some(origin));
                    renewal_count += 1;
                }
                WireOp::Delete { key } => {
                    origins.remove(key);
                }
            }
        }
    }
    assert_eq!(births_of_one.len(), 3);
    assert!(births_of_one.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(renewal_count, 5);
    // One transaction creates two distinct residents with one logical epoch.
    assert_eq!(origins[&2], origins[&3]);
    assert_ne!(origins[&1], origins[&2]);
    {
        let reopened = DurableStore::<u64, OriginValue, H>::open_with_shards(&dir.0, 1).unwrap();
        for (key, expected) in [(1, 111), (2, 22), (3, 33)] {
            assert_eq!(
                reopened.read(&key, |v| v.map(|v| v.0)).unwrap(),
                Some(expected)
            );
        }
    }

    // The exact same key was removed/reinserted. A checksum-valid renewal of
    // its previous birth is invalid, even if an direct reuses the same slot.
    let last = frames.last_mut().unwrap();
    assert_eq!(last.ops.len(), 1);
    match &mut last.ops[0] {
        WireOp::Renew { key, origin, .. } => {
            assert_eq!(*key, 1);
            assert_eq!(*origin, births_of_one[2]);
            *origin = births_of_one[1];
        }
        _ => panic!("expected the final real operation to be renewal"),
    }
    let invalid = Directory::new();
    let payloads: Vec<_> = frames
        .iter()
        .map(|frame| postcard::to_stdvec(frame).unwrap())
        .collect();
    write_frames(&invalid.wal(), &payloads);
    let before = fs::read(invalid.wal()).unwrap();
    let error = match DurableStore::<u64, OriginValue, H>::open_with_shards(&invalid.0, 1) {
        Ok(_) => panic!("old incarnation renewal survived direct-slot reuse"),
        Err(error) => error,
    };
    assert_eq!(
        error.get_ref().and_then(
            |inner| inner.downcast_ref::<integrated_grouped_swiss::lifecycle::ReplayError>()
        ),
        Some(&integrated_grouped_swiss::lifecycle::ReplayError::WrongIncarnation)
    );
    assert_eq!(fs::read(invalid.wal()).unwrap(), before);
}

#[test]
fn durable_payload_births_remain_key_scoped_epochs_across_direct_slot_reuse() {
    exercise_slot_origin::<16>();
    exercise_slot_origin::<64>();
    exercise_slot_origin::<256>();
    exercise_slot_origin::<1024>();
}
