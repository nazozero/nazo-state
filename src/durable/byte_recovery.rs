//! Postcard represents a byte sequence and a byte slice with the same length
//! prefix and payload. Borrow from the input window, then allocate each owned
//! key or value once. Stage transactions privately until the original CRC passes.
use super::*;
use std::io::Read;

const WINDOW: usize = 64 * 1024;
type OwnedOperation = Operation<Vec<u8>, Vec<u8>>;

impl<const SYNC: bool> PersistentStore<Vec<u8>, Vec<u8>, SYNC> {
    /// Open a byte-key, byte-value store with the same journal and clock
    /// contract as [Self::open_with_shards_and_clock]. Large frames need
    /// scratch space proportional to the largest individual operation.
    pub fn open_bytes_with_shards_and_clock(
        path: impl AsRef<Path>,
        shards: usize,
        clock: crate::FixedClock,
    ) -> io::Result<Self> {
        let (wall, monotonic) = clock.sample().ok_or_else(|| invalid("clock range"))?;
        let inner = Store::with_shards(0, shards);
        let mut window = Vec::new();
        let mut operations = Vec::new();
        let replay = |reader: &mut dyn Read, length: usize, crc: u32| {
            read_operations(reader, length, crc, &mut window, &mut operations)?;
            for operation in operations.drain(..) {
                apply_recovered(&inner, wall, monotonic, operation)?;
            }
            Ok(())
        };
        #[cfg(target_os = "linux")]
        let journal = Committer::open_frames(path.as_ref(), false, replay)?;
        #[cfg(not(target_os = "linux"))]
        let journal = Committer::new(Journal::open_frames(path.as_ref(), replay)?);
        Ok(Self {
            #[cfg(target_os = "linux")]
            put_lanes: (0..if SYNC && matches!(&journal, Committer::Parallel(_)) {
                inner.shard_count()
            } else {
                0
            })
                .map(|_| overlap::Lane::new())
                .collect(),
            inner,
            journal,
            clock: Some(clock),
        })
    }
}

fn decode_available(
    mut input: &[u8],
    left: &mut Option<usize>,
    operations: &mut Vec<OwnedOperation>,
) -> Result<usize, postcard::Error> {
    let initial = input.len();
    if left.is_none() {
        match postcard::take_from_bytes::<usize>(input) {
            Ok((count, rest)) => {
                *left = Some(count);
                input = rest;
            }
            Err(postcard::Error::DeserializeUnexpectedEnd) => return Ok(0),
            Err(error) => return Err(error),
        }
    }
    let count = left.as_mut().unwrap();
    while *count > 0 && !input.is_empty() {
        let (op, rest) = match postcard::take_from_bytes::<Operation<&[u8], &[u8]>>(input) {
            Ok(decoded) => decoded,
            Err(postcard::Error::DeserializeUnexpectedEnd) => break,
            Err(error) => return Err(error),
        };
        operations.push(match op {
            Operation::Put {
                key,
                value,
                expires_at,
            } => Operation::Put {
                key: key.to_vec(),
                value: value.to_vec(),
                expires_at,
            },
            Operation::Delete { key } => Operation::Delete { key: key.to_vec() },
        });
        *count -= 1;
        input = rest;
    }
    if *count == 0 && !input.is_empty() {
        return Err(postcard::Error::DeserializeBadEncoding);
    }
    Ok(initial - input.len())
}

fn read_operations(
    reader: &mut dyn Read,
    mut remaining: usize,
    checksum: u32,
    window: &mut Vec<u8>,
    operations: &mut Vec<OwnedOperation>,
) -> io::Result<()> {
    window.clear();
    let mut crc = crc32fast::Hasher::new();
    let mut left = None;
    let mut decode_error = None;
    while remaining > 0 {
        let old = window.len();
        let n = remaining.min(WINDOW);
        window.resize(old + n, 0);
        let next = &mut window[old..];
        reader.read_exact(next)?;
        crc.update(next);
        remaining -= n;
        if decode_error.is_none() {
            match decode_available(window, &mut left, operations) {
                Ok(used) => {
                    window.drain(..used);
                }
                Err(error) => {
                    decode_error = Some(error);
                }
            }
        }
        if decode_error.is_some() {
            window.clear();
        }
    }
    if crc.finalize() != checksum {
        return Err(invalid("journal frame checksum mismatch"));
    }
    if let Some(error) = decode_error {
        return Err(codec_error(error));
    }
    if left != Some(0) || !window.is_empty() {
        return Err(invalid("incomplete journal transaction"));
    }
    Ok(())
}
