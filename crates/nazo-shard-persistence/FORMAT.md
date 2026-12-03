# Shard disk format, version 1

Each shard owns its directory, file lock, manifest, and generation number. There is one writer of these files. All integers are unsigned and little-endian. Keys and values are arbitrary bytes, including empty strings. A key plus its value occupies at most 67,108,864 bytes. CRC32C uses the reflected Castagnoli polynomial 0x82f63b78, initial state 0xffffffff and final complement. The test vector `123456789` yields 0xe3069283. The format carries no cross-shard sequence or transaction identifier.

## Directory and generation

| Name | Contents |
|---|---|
| `.lock` | Lifetime exclusive lock held by the shard worker |
| `manifest` | The one published selector, exactly 52 bytes |
| `snapshot.0`, `snapshot.1` | Selected image and possible staged or retired image |
| `wal.0`, `wal.1` | Matching suffix files in AsyncWalAndSnapshot mode |
| `manifest.next` | Unpublished replacement |
| `init.pending` | Empty, synchronized marker used only for recoverable initial setup |

Generation starts at zero. The active lane is `generation & 1`. The first snapshot is empty and its cut is zero. SnapshotOnly omits the WAL. Reopening requires the existing shard id, count and persistence mode. Unrecognized files in the dedicated shard directory cause open to fail. Missing manifests in data directories require explicit intervention, except for an interrupted initial setup marked by `init.pending`.

## Manifest

| Offset | Bytes | Field |
|---:|---:|---|
| 0 | 8 | ASCII `NZSMAN01` |
| 8 | 4 | Zero-based shard id |
| 12 | 4 | Number of shards |
| 16 | 8 | Generation |
| 24 | 8 | Snapshot cut, the last sequence covered by the image |
| 32 | 8 | Exact snapshot file length, including its header |
| 40 | 4 | CRC32C of the entire snapshot file |
| 44 | 4 | Mode, 0 for SnapshotOnly or 1 for AsyncWalAndSnapshot |
| 48 | 4 | CRC32C of bytes 0 through 47 |

## Snapshot and WAL file headers

Each selected file starts with a 36-byte header. Bytes 0 through 31 use the first five fields of the manifest, with magic `NZSSNP01` for the snapshot or `NZSWAL01` for the WAL. Bytes 32 through 35 contain CRC32C of the preceding 32 bytes. Open checks the exact expected header against the manifest and shard configuration. All bounds precede allocation during recovery. Restored data stays private until that shard passes validation.

Snapshot entries follow consecutively until the manifest length is exhausted. Each consists of `key_len:u32`, `value_len:u32`, `key[key_len]`, `value[value_len]`. The snapshot source supplies each live key once. The complete snapshot CRC seals the image, including the final record. Bad selected images, corrupt manifests and wrong WAL headers fail recovery.

## WAL record

| Offset | Bytes | Field |
|---:|---:|---|
| 0 | 1 | Opcode, 1 for Put or 2 for Delete |
| 1 | 8 | Shard-local sequence |
| 9 | 4 | Key length K |
| 13 | 4 | Value length V, zero for Delete |
| 17 | K | Key |
| 17 + K | V | Value |
| 17 + K + V | 4 | CRC32C over this record's opcode, sequence, lengths, key and value |

The frame overhead is 21 bytes. The initial sequence is `cut + 1`; each following frame advances it by one. Delete and Put of an empty value have different opcodes. Replaying a Delete of an absent key is harmless.

Recovery applies the verified contiguous prefix. A partial record, out-of-bounds payload length or bad frame CRC causes truncation from that record's start through EOF, including any later records. Recovery reports the number of discarded bytes. This policy also applies to corruption in the middle; it intentionally sacrifices that shard's suffix. A valid-CRC frame with a sequence gap, unknown opcode or nonempty Delete value fails open. Real read, seek, truncate and sync errors propagate to the caller. A second open sees a clean end after a successful repair. CRC32C is an accidental-corruption check. The files assume a trusted directory and cooperating processes.

## Publication and retirement

The worker drains its pre-cut batch and flushes the existing user-space WAL buffer to the OS. It streams the new snapshot into the inactive lane, flushes its buffer, and creates a new empty WAL there when WAL is enabled. The new file header identifies the cut. The worker writes `manifest.next` and atomically renames it over `manifest`, switches its open WAL and unlinks the old lane. Mutations admitted during the scan are in the next queue and form the new WAL suffix.

Automatic OsManaged rotation performs zero file or directory fsyncs. It relies on a live OS for its file contents and atomic rename. A synchronized rotation, requested by another file policy or a forced save that performs a rotation, additionally synchronizes the new image, new WAL when enabled, temporary manifest and directory before rename, then the directory again after rename and before reclaim. Initial creation and open-time repair use synchronization independently of the ordinary write policy. An explicit WAL flush without a new rotation synchronizes that WAL only. A previously unsynchronized image remains outside any stronger cross-generation power-loss promise.

Opening an existing shard synchronizes the observed manifest's directory before reusing an inactive lane. It validates and replays the selected files before removing abandoned scratch.

A process kill before the rename leaves the prior generation selected. After rename, an intact OS sees the new generation. An error near publication can leave a complete new generation even if the save returned an error. An I/O error during append, flush or publication closes that disk handle to subsequent writes. At most two image lanes and two WAL lanes exist per shard, including abandoned scratch. The WAL threshold requests compaction. It is an operational trigger rather than a fixed disk quota.

Ordinary mutation acknowledgment covers memory admission. OS-managed writes may still be in a queue or the kernel page cache. The sync modes operate in the background and do not change that foreground acknowledgment. These file transitions are local to the shard; the format promises neither a whole-engine recovery line nor survival of all acknowledged writes through power loss.
