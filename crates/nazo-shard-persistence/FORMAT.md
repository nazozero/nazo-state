# Shard disk format, version 2

Each shard owns its directory, file lock, manifest, and generation number. There is one writer of these files. All integers are unsigned and little-endian. Keys and values are arbitrary bytes, including empty strings. A key plus its value occupies at most 67,108,864 bytes. CRC32C uses the reflected Castagnoli polynomial 0x82f63b78, initial state 0xffffffff and final complement. The test vector `123456789` yields 0xe3069283. The format carries no cross-shard sequence or transaction identifier.

## Directory and generation

The database root owns only layout metadata. Shard `N` lives in `shard_N/`, using unpadded decimal names. Shard placement starts with the FNV-1a 64-bit offset basis 0xcbf29ce484222325. For each key byte, XOR the byte into the hash and multiply modulo 2^64 by 0x100000001b3. The shard id is `(hash ^ (hash >> 32)) & (shards - 1)`. The shard count is a power of two.

The root layout marker is a directory named `state.wal/`. It contains a directory named `layout-v2-{shards}-{mode}` with unpadded decimal shard count and mode `wal` or `snapshot`. First open builds the identity in `.stage-layout-v2-{shards}-{mode}/` and atomically renames the nonempty directory to `state.wal/`. A contender cannot replace the published identity. Only openers with matching settings may finish creating shard directories. `state.wal/ready/` records that all expected shard directories exist. A matching interrupted setup can resume. A ready layout with a missing shard directory fails open. These root names are used at startup and carry no sequence or transaction state.

Each shard directory uses these names.

| Name | Contents |
|---|---|
| `.lock` | Lifetime exclusive lock with an initialized marker after first successful open |
| `snapshot.bin` | Published image followed by the 52-byte generation selector |
| `snapshot.next` | Staged replacement image and selector before publication |
| `wal_0.log`, `wal_1.log` | Alternating suffix files in AsyncWalAndSnapshot mode |
| `init.pending` | Empty, synchronized marker used only for recoverable initial setup |

Generation starts at zero. The active lane is `generation & 1`. The first snapshot is empty and its cut is zero. SnapshotOnly omits the WAL. Reopening requires the existing shard id, count and persistence mode. Unrecognized files in the dedicated shard directory cause open to fail. Missing published snapshots in initialized directories require explicit intervention, except for an interrupted initial setup marked by `init.pending`.

## Generation selector at the end of snapshot.bin

| Offset | Bytes | Field |
|---:|---:|---|
| 0 | 8 | ASCII `NZSMAN01` |
| 8 | 4 | Zero-based shard id |
| 12 | 4 | Number of shards |
| 16 | 8 | Generation |
| 24 | 8 | Snapshot cut, the last sequence covered by the image |
| 32 | 8 | Snapshot body length including its header and excluding the selector |
| 40 | 4 | CRC32C of the snapshot body excluding the selector |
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

The frame overhead is 21 bytes. Sequence numbers start at `cut + 1` and advance by one per frame. Delete and Put of an empty value have different opcodes. Replaying a Delete of an absent key is harmless.

Recovery applies the verified contiguous prefix. A partial record, out-of-bounds payload length or bad frame CRC causes truncation from that record's start through EOF, including any later records. Recovery reports the number of discarded bytes. The same truncation rule discards the suffix when corruption occurs in the middle. A valid-CRC frame with a sequence gap, unknown opcode or nonempty Delete value fails open. Real read, seek, truncate and sync errors propagate to the caller. A second open sees a clean end after a successful repair. CRC32C is an accidental-corruption check. The files assume a trusted directory and cooperating processes.

## Publication and retirement

The worker drains its pre-cut batch and flushes the existing user-space WAL buffer to the OS. It streams the new snapshot into snapshot.next, flushes its buffer, and creates a new empty WAL in the inactive log slot when WAL is enabled. The new file header identifies the cut. The worker appends the generation selector to `snapshot.next` and atomically renames that file over `snapshot.bin`, switches its open WAL and unlinks the old lane. Mutations admitted during the scan are behind the cut in the same shard queue and form the new WAL suffix.

Automatic OsManaged rotation performs zero file or directory fsyncs. It relies on a live OS for its file contents and atomic rename. The same policy applies to `drain_shard` and orderly close. A rotation under EverySec or BatchSize, or one performed in response to `flush_shard`, additionally synchronizes the new WAL when enabled, complete staged image with its selector and directory before rename, then the directory again after rename and before reclaim. Initial creation and open-time repair use synchronization independently of the ordinary write policy. An explicit WAL flush without a new rotation synchronizes that WAL only. A previously unsynchronized image retains its original power-loss guarantees.

Opening an existing shard synchronizes the observed manifest's directory before reusing an inactive lane. It validates and replays the selected files before removing abandoned scratch.

A process kill before the rename leaves the prior generation selected. After rename, an intact OS sees the new generation. An error near publication can leave a complete new generation even if the save returned an error. An I/O error during append, flush or publication closes that disk handle to subsequent writes. At most one published image, one staged image and two WAL slots exist per shard, including abandoned scratch. The WAL threshold requests compaction. It is an operational trigger rather than a fixed disk quota.

Ordinary mutation acknowledgment covers memory admission. OS-managed writes may still be in a queue or the kernel page cache. The sync modes operate in the background and do not change that foreground acknowledgment. Each shard can recover to a different sequence. Data in memory or the OS cache can be lost on power failure.

The v2 marker refuses v1 directories. Converting old databases requires a separately verified migration.
