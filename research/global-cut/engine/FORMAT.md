# Shard disk format, version 1

Each shard owns its directory, file lock, manifest, and generation number. There is one writer of these files. All integers are unsigned and little-endian. Keys and values are arbitrary bytes, including empty strings. A key plus its value occupies at most 67,108,864 bytes. CRC32C uses the reflected Castagnoli polynomial 0x82f63b78, initial state 0xffffffff and final complement. The test vector `123456789` yields 0xe3069283. The format carries no cross-shard sequence or transaction identifier.

## Directory and generation

The database root owns only layout metadata. Shard `N` lives in `shard-N/`, using unpadded decimal names. Shard placement starts with the FNV-1a 64-bit offset basis 0xcbf29ce484222325. For each key byte, XOR the byte into the hash and multiply modulo 2^64 by 0x100000001b3. The shard id is `(hash ^ (hash >> 32)) & (shards - 1)`. The shard count is a power of two.

The root layout marker is a directory named `state.wal/`. It contains a directory named `layout-v1-{shards}-{mode}` with unpadded decimal shard count and mode `wal` or `snapshot`. First open builds the identity in `.stage-layout-v1-{shards}-{mode}/` and atomically renames the nonempty directory to `state.wal/`. A contender cannot replace the published identity. Only openers with matching settings may finish creating shard directories. `state.wal/ready/` records that all expected shard directories exist. A matching interrupted setup can resume. A ready layout with a missing shard directory fails open. These root names are used at startup and carry no sequence or transaction state.

Each shard directory uses these names.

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

The frame overhead is 21 bytes. Sequence numbers start at `cut + 1` and advance by one per frame. Delete and Put of an empty value have different opcodes. Replaying a Delete of an absent key is harmless.

Recovery applies the verified contiguous prefix. A partial record, out-of-bounds payload length or bad frame CRC causes truncation from that record's start through EOF, including any later records. Recovery reports the number of discarded bytes. The same truncation rule discards the suffix when corruption occurs in the middle. A valid-CRC frame with a sequence gap, unknown opcode or nonempty Delete value fails open. Real read, seek, truncate and sync errors propagate to the caller. A second open sees a clean end after a successful repair. CRC32C is an accidental-corruption check. The files assume a trusted directory and cooperating processes.

## Publication and retirement

The worker drains its pre-cut batch and flushes the existing user-space WAL buffer to the OS. It streams the new snapshot into the inactive lane, flushes its buffer, and creates a new empty WAL there when WAL is enabled. The new file header identifies the cut. The worker writes `manifest.next` and atomically renames it over `manifest`, switches its open WAL and unlinks the old lane. Mutations admitted during the scan are in the next queue and form the new WAL suffix.

Automatic OsManaged rotation performs zero file or directory fsyncs. It relies on a live OS for its file contents and atomic rename. The same policy applies to `drain_shard` and orderly close. A rotation under EverySec or BatchSize, or one performed in response to `flush_shard`, additionally synchronizes the new image, new WAL when enabled, temporary manifest and directory before rename, then the directory again after rename and before reclaim. Initial creation and open-time repair use synchronization independently of the ordinary write policy. An explicit WAL flush without a new rotation synchronizes that WAL only. A previously unsynchronized image retains its original power-loss guarantees.

Opening an existing shard synchronizes the observed manifest's directory before reusing an inactive lane. It validates and replays the selected files before removing abandoned scratch.

A process kill before the rename leaves the prior generation selected. After rename, an intact OS sees the new generation. An error near publication can leave a complete new generation even if the save returned an error. An I/O error during append, flush or publication closes that disk handle to subsequent writes. At most two image lanes and two WAL lanes exist per shard, including abandoned scratch. The WAL threshold requests compaction. It is an operational trigger rather than a fixed disk quota.

Ordinary mutation acknowledgment covers memory admission. OS-managed writes may still be in a queue or the kernel page cache. The sync modes operate in the background and do not change that foreground acknowledgment. Each shard can recover to a different sequence. Data in memory or the OS cache can be lost on power failure.

## Sealed source and archive format (F4, Linux research)

`Engine::open_sealed(live, config)` creates or reopens the separate `layout-v1-N-sealed` format for WAL mode. The layout owns a random 16-byte branch identifier and two witness slots per shard. An unsealed database cannot be promoted by reading it back. Restoration of a selected sealed archive starts a fresh branch after the archive bytes have passed their original witnesses. Independently cloning complete live directories bypasses this branch-creation API.

Each witness is 160 bytes. It contains the eight bytes `NZSEAL01`, the branch ID, the 52-byte native manifest (including shard, partition count, base generation and cut), ending sequence and exact WAL length as little-endian u64, 32-byte SHA-256 of the snapshot and WAL prefix respectively, and IEEE CRC32 of the preceding bytes. The worker hashes the bytes it emits, including native file headers and frame trailers. Re-reading the source only verifies these expected hashes. Live witnesses reside under `state.wal/layout-v1-N-sealed/seal-ID.PARITY`. The active manifest chooses the generation. Before serving its first open the engine records `complete` after initializing all shards, so an established empty shard cannot become a new genesis.

The worker flushes a batch's WAL to the OS, writes the next witness and atomically renames it before completing that batch. `OsManaged` adds a 160-byte write and a rename per naturally flushed batch. The sync-requested path also synchronizes the WAL, the witness before rename, and its directory after rename. Rotation creates the new generation's writer hashes and witness before publishing its native selector. Ordinary write ACK still means admission to memory. Reopen checks the actual snapshot/WAL bytes it applies against their previously published witness. A process kill between WAL flush and witness rename can discard a complete unwitnessed suffix. Missing, altered or short witnessed bytes cause an error. Unsynchronized live batches carry no physical-power-loss durability claim. Identifying an unrelated complete database substituted together with all its anchors requires an external expected identity.

`engine.save_checkpoint_with(archive, CheckpointMode::FullCopy)` and `CheckpointMode::ReuseSnapshot` require the same source identities on a sealed database. Both verify the selected prior archive snapshot when its encoded base manifest and SHA-256 match the new source. FullCopy writes another copy. ReuseSnapshot links the prior archive-owned file into the new slot and validates the linked inode. Both read and check the current source, independently copy the entire WAL prefix and replay it strictly. The archive requires exclusive trusted management during these operations. Active live files stay independent. Damage to a shared archived inode can invalidate both slots.

The sealed root magic is `NZWCUT03`. Its 20-byte header contains magic, epoch and shard count. Each shard contributes a 12-byte native cut/checksum and a 160-byte writer witness. SHA-256 of the complete header and descriptors forms its 32-byte trailer. A two-shard published root is 396 bytes. The initial empty root uses the existing 24+12×N-byte encoding. The archive retains F3 staging, two-slot publication, directory syncing and exclusive restore into a new live path. The public restore entry point selects the format from the archive root.
