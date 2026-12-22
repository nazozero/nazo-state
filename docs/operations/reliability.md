# Instance-level reliability

Embedded ByteStore defaults to memory-only. Embedded DurableStore and WriteStore
publish after synchronization and OS write respectively. The TCP service has
its own [visibility and acknowledgement contract](#loopback-service).

| Instance | Successful mutation | Publication | Stable confirmation |
|---|---|---|---|
| `ByteStore` | Atomic byte change completed | Under the original shard guards | None |
| `WriteStore` | Entire transaction frame written to the OS | After the complete write | Explicit prefix barrier or checkpoint |
| `DurableStore` | Entire batch synchronized | After successful synchronization | Every successful mutation |

```rust,no_run
use nazo_state::WriteStore;
# fn main() -> std::io::Result<()> {
let state = WriteStore::open("state")?;
state.insert("session".into(), vec![1, 2, 3])?;
let prefix = state.written_prefix()?;
// Additional writes do not change the captured minimum prefix.
prefix.sync()?;
# Ok(()) }
```

`written_prefix()` captures the completed OS-write ticket under the journal
mutex. It includes all mutations that successfully returned before capture;
concurrent not-yet-completed writes may be excluded. A natural batch can include
complete frames whose callers have not yet published or returned. The sequence
is diagnostic, starts at zero on each open, and is neither a portable LSN nor a
transaction identifier. Private fields and the owner borrow prevent a number
from being used as a receipt for another instance or a reopened directory.

`prefix.sync()` synchronizes **at least** that prefix. Later written frames may
also become stable, but do not extend its logical target. It acquires exclusive
journal ownership, never a shard guard, and does not wait for later writes to
publish. Existing I/O, OS scheduling and lock contention can delay the call;
there is no latency deadline or fairness guarantee. `WriteStore::sync()` is
capture followed by synchronization. `durability_barrier()` provides the same
operation for the shared compile-time implementation; on Sync it checks health,
since completed mutations already crossed a barrier.

There is no background writer, timer, durable-watermark index or implicit final
sync in Write Drop. Each explicit call checks current handle health, even if an
earlier call already confirmed that prefix. An earlier successful confirmation
is not retracted by a later error; repeating the call after failure returns an
error rather than consulting a remembered confirmation ledger.

## Errors and recovery

Encoding or a supported update callback failing before append does not publish
its staged changes. Short writes and EINTR use `write_all`'s existing continuation
rules. WriteZero, EIO, ENOSPC and failed synchronization poison the handle and wake
waiters. Later data reads, mutations, callbacks, barriers and maintenance are
rejected. An already admitted callback may overlap a failure on another shard;
its external side effects are not rolled back. This is the existing Sync rule.

An I/O error is **not** proof of absence: a complete frame can have reached the
OS or storage before the error, and can appear on reopening. Previously published
Write state is not undone when a subsequent barrier fails. Reopen after resolving
the fault; do not treat a failed handle as an alternate readable truth. The
directory remains exclusively owned until the handle is dropped.

With the same healthy OS, files and volume surviving process termination, a
successful Write has left the process's private memory. System failure can lose
unsynchronized data or leave a damaged image which is rejected. This is not a
promise of bounded loss age, bounded dirty pages, automatic repair, or successful
recovery from every system failure. A successful barrier inherits the existing
filesystem/device synchronization assumptions. Neither SIGKILL tests nor
constructed torn-file tests certify physical power loss.

Recovery still rejects complete invalid headers/CRC/payloads, discards only the
recognized incomplete final frame, and installs no externally accessible store
until open succeeds. Recovery interprets keys and values as byte strings. Applications open typed views after recovery and validate field layouts in their codecs. Existing data must use the same byte schema, since the WAL contains no application type identifier. Persisted absolute deadlines require a trustworthy wall clock across restarts. Ordinary WALs record seconds and nanoseconds since the Unix epoch. Windows replay and checkpoint preserve this precision, including records written on Unix. A fixed-clock projection to a Windows `SystemTime` can represent 100 ns ticks and returns `None` for a finer instant. The WAL is not authenticated storage or a
freshness witness against replacement by an older valid file.

## Compact WAL

The writer selects the representation for each change. Embedded callers can declare a deadline-only edit with `OrderedBatch::expire`. On an ordinary WAL, a deadline change can refer to the existing bytes.
A permanent predecessor can take a finite deadline directly. With one fixed
wall-to-monotonic clock mapping, shortening a finite deadline also preserves
the implication that a live result had a live predecessor at reopen. Other
renewals and cancellations can carry the value length and the new absolute
deadline (or permanence). The writer uses a full value when the extra on-disk
bytes are no larger than one unresolved key and its recovery descriptor. Recovery first replays complete frames and discards expired
rows. If a renewal leaves a live key whose body was already discarded, the
opener rescans the same locked file through the last frame needed by the keys that
remain unresolved at the end of the first pass. A later full replacement or delete
can eliminate a key from that set. The first pass still validates the complete log.
It reconstructs the required bodies and field edits before repairing a torn
tail or admitting a caller. This can add a sequential scan at startup. A
Linux extent journal retains full images for those renewals and cancellations.

A fixed-width edit smaller than its enclosing value can record its offset and
new bytes. A finite row uses this representation when the handle's fixed
clock can reproduce its absolute deadline. Recovery checks the predecessor
and bounds. Whole-value edits and finite field edits with independently
sampled clocks use the full-image path. The writer handles already-due edits
with the existing deletion semantics.

## Checkpoint, dependency domains and resource limits

For ordinary TCP journals, `NZCHECKPOINT` runs on a worker created on
first use. Each shard is split into two stripes using the low bit of the
physical key hash. The worker scans the table under a separate read guard
for each stripe and encodes matching rows directly. This visits the bucket
array twice but encodes each row once without building a key list or looking
up values again. Resizes and moves between storage classes do not affect
stripe membership. The guard covers encoding only. CRC calculation and
file writes follow after the guard is released.

The encoder splits a stripe at record boundaries and reuses up to two
1 MiB blocks between stripes. Extra blocks and oversized records are
released after the stripe is written. A native value can exceed a block
during encoding. Peak temporary memory still scales with the largest
encoded stripe and the largest intervening WAL frame.

Each stripe has a WAL frame position sampled under its guard. After the
last stripe, the worker captures a complete WAL boundary and scans the
interval once. It retains operations newer than the affected stripe's cut,
copying their encoded bytes directly when the frame fits the input window.
Cross-key
transactions are projected by physical key because their records describe
the result for each key independently. The unpublished file becomes a consistent prefix only after all shards
and these corrections are present. The worker copies subsequent complete
frames verbatim and syncs the temporary generation while appends continue.
The worker reuses the same unpublished inode and cursor for up to 96
catch-up passes. If more than 256 KiB remains after 96 passes or two
seconds of catch-up, the request fails and the old generation stays
authoritative. The time budget does not interrupt a pending filesystem call. Final publication excludes appends while it copies
and syncs at most 256 KiB of remaining data, renames the replacement and
syncs the directory. This limits bytes, not storage latency. Recovery
opens only the published journal. Peak disk space includes both files.
A request waits for publication and cleanup before receiving success.

### Linux fixed-seal checkpoint (experimental)

Set `NAZO_FIXED_SEAL=1` before starting the Linux TCP server to opt in for
ordinary WAL stores, including always, everysec and no. The default remains
the bounded catch-up procedure above. Embedded checkpoints, extent storage
and other operating systems keep their existing algorithms.

The worker prepares one successor at checkpoint time. A directory-synced
intent references both WALs before the descriptor exchange. The first
conversion hard-links the old ordinary WAL, so the filesystem must support
hard links and directory synchronization. Only the append owner writes the
successor. An everysec or explicit fence waits for the sealed predecessor.
Always has already synced each completed batch. The worker projects the
finite scan interval once, then syncs and publishes the snapshot. Publication
does not acknowledge later writes. A retry with two WALs retains the active
file and records a complete-frame offset instead of rotating again.

Keep **the entire store directory**, including `.nazo-fixed`. While the
checksummed `NZSTFIX1` root is in use, copying only `state.wal` is insufficient.
Older readers reject this magic. To downgrade, restart with this build and
the flag unset, verify successful recovery and stop cleanly. Startup replays
a separately reconstructed ordinary WAL before replacing the root and
reclaiming unreferenced generations. Allow disk space for that additional
copy. Admission reserves twice the prior snapshot plus active log estimate
and 256 MiB of headroom. This is a free-space check, not a filesystem quota.
The foreground log can still grow during a checkpoint. A space refusal
backs off for one second. Real I/O errors fence the writer.

### Linux online checkpoint writeback experiment

Set `NAZO_CHECKPOINT_SYNC_RANGE_MIB=4` to request background writeback of
each complete 4 MiB snapshot range after releasing the shard guard. This
works with either online checkpoint policy. All other values (including
the default, 0) and non-Linux builds leave the hint disabled. Unsupported
or denied hints disable further requests for that scan. Storage errors
propagate. The kernel may block even a write-only hint under pressure.
File and directory syncs still determine durability.

### Opening older experimental stores

If the store contains `.nazo-parts/base`, opening it fails to prevent
silent loss of writes outside `state.wal`. Keep the entire directory intact.
Stop the writer and back up the directory. Use the Linux build from
`e4757a6d` with its default single-file configuration to reopen the store,
complete a checkpoint and shut down cleanly. Verify that the marker is gone
before upgrading. Never delete the marker manually.

### Embedded checkpoint

The embedded checkpoint takes one upgradable read guard per shard, in shard order. This
excludes mutations through durable publication. Ordinary reads
can continue. The checkpoint captures one time for all expiry decisions and
converts live finite deadlines to their absolute WAL timestamps. It streams the
existing frame format into a temporary file, fills in its length and checksum,
and synchronizes the unpublished replacement. On Linux the encoder can start writeback of completed 4 MiB ranges while it continues to generate the snapshot. It stops requesting ranges if the kernel declines the hint or a request takes as long as generating its preceding range. A Write barrier can still
synchronize the published WAL during preparation. A barrier that finishes its
I/O after a checkpoint preparation error rechecks the terminal health flag.

Publication takes exclusive journal ownership. It waits for an active
barrier, rechecks journal health, renames the replacement, and synchronizes the
directory. The extent format also synchronizes each new lane and the directory
before the rename. Once the replacement is durable, shard writers can proceed
while the checkpoint caller reclaims the old history. For the single-file WAL,
this includes closing the last descriptor of the unlinked WAL inode. For the
extent format, it includes removing the old files and synchronizing their
directory. A second checkpoint waits for reclamation before locking any shards.
An extent cleanup failure fences the store. Writes already acknowledged on the
new generation retain their normal recovery guarantee.
A caller that arrives before an overlapping checkpoint finishes encoding
can share its publication when the image has no live finite deadlines. On a
fixed-clock handle, it can also share the cut if the earliest live deadline
still lies in the future when the waiting caller acquires the checkpoint lock. Writers remain excluded
until the replacement is durable.
The caller waits for successful synchronization, replacement and old-file
reclamation. A later call may reuse that durable image after excluding writers,
draining any published work and checking the journal prefix. Intervening writes
or an elapsed deadline require a fresh image. A resampled wall clock with live
finite deadlines also requires a fresh image.
After the checkpoint returns successfully, earlier captured
prefix receipts remain meaningful because their effects are present or superseded
in that synchronized image. Logical tickets continue across checkpoints.

Terminal journal I/O failure during checkpoint poisons the handle, including a directory error after
rename: the outcome is uncertain, and reopening can find the old or replacement
recovery state. Preparation errors in clock sampling, deadline conversion or
serialization return before journal replacement and do not by themselves poison
an otherwise healthy handle.

On Linux, overlapping permanent Sync puts can share one flush. Each keeps
its own WAL frame and returns after synchronization and publication. On an
ordinary disk WAL, already waiting borrowed puts on the same shard can
commit together in admission order. At most 64 callers per store participate
in this coordination, including callers performing I/O. Other callers
continue through their native shard lock. Owned inserts retain the usual
exchange path. On tmpfs and ramfs the ordinary WAL uses its existing
synchronization path. Extent WALs coordinate owned inserts of exactly the
same key and return each live predecessor. Each extent lane admits up to 64
preparing and queued requests in addition to its committing group. Applications
must bound caller counts and value sizes. WAL history and unsynced exposure grow until
the host requests barriers/checkpoints. Checkpoint needs disk space for the old and
new files. The encoder stages small rows until it reaches the 64 KiB flush window.
It writes a key or value of at least 64 KiB from the guarded row, gathering the
pending framing and the borrowed field in a vectored write. Short writes finish
before checksum and length accounting advance. Staging can exceed the window
by the small fields and framing of one row. Readers can still wait for conflicting operations.
No automatic cadence, disk quota, total-RSS bound or hard RPO is implied.

One instance/directory is one reliability and transaction domain. A transaction
observing an earlier same-instance write is enqueued after its predecessor in
the same WAL, so a valid surviving prefix includes that predecessor. Different
instances do **not** gain combined atomicity or protected read-from dependencies.
Before a stronger domain relies on a weaker one, the application must establish
the required durable predecessor, use a common domain, or retain a separate
authoritative decision sufficient to reconstruct both. This API does not offer
per-key modes or an unprotected mixed-domain transaction API.

## Loopback service

```
nazo-state-server 127.0.0.1:6379 64
nazo-state-server 127.0.0.1:6379 64 ./db
nazo-state-server 127.0.0.1:6379 64 ./db --appendfsync no --ack-after-write yes
nazo-state-server 127.0.0.1:6379 64 ./db --appendfsync everysec --ack-after-write no
```

A directory enables the native binary WAL. Without one the server runs in memory.
Optional `--appendonly yes|no` must agree with the directory. The server rejects
the former positional `write` mode. Positional `sync` still selects the default
`always`. Inspect effective startup settings with `CONFIG GET`. They cannot be
changed on a running WAL. The embedded store API is unchanged.

| appendfsync | ack-after-write yes (default) | ack-after-write no |
| --- | --- | --- |
| always (default) | Wait for the synchronized contiguous prefix | Same guarantee, effective setting is yes |
| everysec | Wait for the OS write | Reply after ordered queue admission and publication |
| no | Wait for the OS write | Reply after ordered queue admission and publication |

Early replies are optional even when enabled. Once queued frame capacity plus
accounting overhead reaches 1 MiB, the current connection waits for its
written prefix at the end of that turn. Other connections can still run.
The writer drains one batch while the next fills. Each queued batch is
limited to 64 MiB of charged frames, except that a single larger legal
transaction can occupy a batch alone. Overflow fails admission before
publication rather than blocking under shard locks.

With early replies a process crash or a later I/O error can lose acknowledged
changes. A failed journal blocks subsequent mutations with MISCONF. OS writes
alone do not protect against host failure. A dedicated timer synchronizes dirty
written prefixes about once a second in `everysec`, including after traffic stops.
Appending can continue during this sync. Only the written prefix captured
before it started is certified. Slow I/O can extend that interval. With `no`, use `NZSYNC` for an explicit
durability boundary. A barrier covers prior admitted writes across connections,
including those acknowledged before the OS write.

On the ordinary WAL the server reserves frame order under the affected shard
guards and publishes in memory. I/O can be shared across connections. A
reader can see an unacknowledged change, even one that will be lost on failure.
Reads and failed conditions that make no change take no ticket and do not
confirm the observed write. A later ticket cannot bypass a gap in the confirmed prefix.
Existing extent directories retain their synchronous storage path.

A pipeline runs in connection order. Each transaction retains its own atomic
frame. A batch of commands is not an atomic transaction. A terminal I/O failure
fences the store until reopen. Pending replies may be lost when the connection
closes. Complete unacknowledged frames can survive recovery, so check the
recovered state before retrying non-idempotent operations.

NZSYNC confirms the captured prefix on stable storage. NZCHECKPOINT
installs a durable checkpoint. Both take no arguments and fail in Memory.
An explicit barrier ends the current admission turn. A failed barrier does
not admit a pipelined suffix on that connection.

### Embedded batch APIs

Native callers use `PersistentStore::ordered_batch` with distinct keys in caller-defined positions. The callback can inspect the latest value at a position, set a change, alter an expiration and finish each logical command. A callback error discards the staged group before journal admission. Store callbacks must not re-enter the store. Native `PublishFirstStore::<false>` and `PublishFirstStore::<true>` expose a separate publication contract over an ordinary WAL. They open existing ordinary files or create new ones and reject extent roots. They enqueue ordered frames while holding the affected guards, publish, then wait for the selected I/O before returning. Concurrent I/O leadership can write a frame while another caller is completing publication. A read can observe a tentative result. A dependent conditional write, even one with no change, waits for its predecessor. A barrier covers its captured prefix and a checkpoint drains admitted work at the protected snapshot cut. A terminal error fences the handle. Recovery accepts complete checksummed frames and truncates an incomplete tail.

For example, this embedded group writes a document and its version in one recoverable frame. The second frame marks the job ready. A recovery prefix can include only the first frame. The call returns success after both frames meet the selected Sync policy.

```rust
use nazo_state::{Change, PublishFirstStore};
use std::{io, path::Path};

fn publish_job(dir: &Path, document: Vec<u8>) -> io::Result<()> {
    let db = PublishFirstStore::<true>::open(dir)?;
    db.ordered_batch(&[b"document", b"version", b"status"], |batch| {
        batch.set(0, Change::set(document))?;
        batch.set(1, Change::set(b"1".to_vec()))?;
        batch.finish_command()?;
        batch.set(2, Change::set(b"ready".to_vec()))?;
        batch.finish_command()
    })
}
```
