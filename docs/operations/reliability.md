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
tail or admitting a caller. A resize or a staged vector renewal after a byte
edit can require another scan from the saved base image. Recovery uses the
same predecessor checks for live rows and reconstructed rows. A two-byte
prefix alone cannot identify a copied vector.

A fixed-width edit smaller than its enclosing value can record its offset and
new bytes. A finite row uses this representation when the handle's fixed
clock can reproduce its absolute deadline. Recovery checks the predecessor
and bounds. Whole-value edits and finite field edits with independently
sampled clocks use the full-image path. The writer handles already-due edits
with the existing deletion semantics.

## Checkpoint, dependency domains and resource limits

For resident stores, embedded callers run the online checkpoint directly.
TCP runs `NZCHECKPOINT` on a worker created on first use. The
[disk and tiered modes](server.md#disk-and-tiered-storage) use their
maintenance thread to compact the log.

The resident algorithm splits each shard into two stripes using the low bit of the
physical key hash. The encoder scans the table under a separate read guard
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
last stripe, the coordinator captures a complete WAL boundary and scans the
interval once. It retains operations newer than the affected stripe's cut,
copying their encoded bytes directly when the frame fits the input window.
Cross-key transactions are projected by physical key. Each operation records
the result for its own key. Writes after a successful
file switch continue on the successor while the snapshot is published.

### Fixed-seal checkpoints

**Disk format change on Linux, Windows and macOS. Start with a new data
directory. There is no in-place upgrade or downgrade.** Never copy just
`state.wal`. Stop the server before copying the entire directory, including
`.nazo-fixed`.

Before the first checkpoint, `state.wal` contains the initial `NZSTLOG1`
generation. The first cut hard-links that generation into the private
directory. The filesystem must support hard links, replacement of open
files and directory synchronization. A checksummed `NZSTFIX1` root names
both generations before the append handle changes. The predecessor is
synchronized before a fence can confirm later writes. The snapshot is
synchronized and renamed before publishing the final root. Only after
synchronizing its parent directory may the old files be retired.

Recovery validates the chain and replays it through a private temporary
file, keeping the root and active log in place. Allow space for this copy.
A retry with two logs records a verified frame boundary in the active log
instead of creating a third one. On Linux, admission reserves twice the
estimated image size plus 256 MiB. An online space refusal backs off for
one second. Real I/O failures fence the writer.

### Linux online checkpoint writeback experiment

Set `NAZO_CHECKPOINT_SYNC_RANGE_MIB=4` to request background writeback of
each complete 4 MiB snapshot range after releasing the shard guard. All other values (including
the default, 0) and non-Linux builds leave the hint disabled. Unsupported
or denied hints disable further requests for that scan. Storage errors
propagate. The kernel may block even a write-only hint under pressure.
File and directory syncs still determine durability.

### Opening older experimental stores

If the store contains `.nazo-parts/base`, opening it fails to prevent
silent loss of writes outside `state.wal`. Keep the entire directory intact.
Recover with the original build and export the data before starting a new
store. Never remove the marker manually.

### Embedded checkpoint

An embedded `WriteStore` serializes snapshot publication with explicit sync
barriers so a publication failure can fence waiting callers. `DurableStore` and
background TCP checkpoints skip this extra gate. Large unlinked files close
in a bounded background task. Small files and overlapping retirements close
on the caller.

Checkpoint callers share a lock. A later caller may reuse the last successful
cut if the completed prefix is unchanged and the image has no finite deadlines.
A fixed-clock handle can also reuse the cut until its earliest live deadline.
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
synchronization path.

Applications must bound caller counts and value sizes. A checkpoint needs
space for both the old and new files. Readers may wait for conflicting writes.
No automatic cadence, disk quota, total-RSS bound or hard RPO is implied.

One instance/directory is one reliability and transaction domain. A transaction
observing an earlier same-instance write is enqueued after its predecessor in
the same WAL, so a valid surviving prefix includes that predecessor. Different
instances do **not** gain combined atomicity or protected read-from dependencies.
Before a stronger domain relies on a weaker one, the application must establish
the required durable predecessor, use a common domain, or retain a separate
authoritative decision sufficient to reconstruct both. This API does not offer
per-key modes or an unprotected mixed-domain transaction API.

## Container

The GHCR image uses the release's static musl binaries on Linux AMD64, ARM64,
ARMv7 and 386. Pin a version without the leading `v`, or use `latest` for stable
releases and `next` for prereleases. The image uses the server defaults, in memory on 127.0.0.1:6379 with up to 10,000 connections.
Use host networking on Linux for local plaintext access. For persistence, mount
a volume writable by UID 65532 and pass the data directory explicitly.

```sh
docker run --rm --network host -v nazo-data:/data \
  ghcr.io/nazozero/nazo-state:latest /data
```

For a Docker bridge, bind to a non-loopback address inside the container.
For plaintext on a trusted bridge, publish the port on host loopback only:

```sh
docker run --rm -p 127.0.0.1:6379:6379 ghcr.io/nazozero/nazo-state:latest 0.0.0.0:6379
```

Other containers on the bridge can still connect directly. Restrict access
to the network and configure authentication. To use mutual TLS instead, give
UID 65532 read access to the server key, certificate and trusted CA. Keep
client private keys outside the container. The server certificate must cover
the address or hostname clients use.

```sh
docker run --rm -p 127.0.0.1:6379:6379 -v "$PWD/server-tls:/tls:ro" \
  ghcr.io/nazozero/nazo-state:latest 0.0.0.0:6379 \
  --tls-cert-file /tls/server.crt --tls-key-file /tls/server.key --tls-ca-cert-file /tls/ca.crt
```

## Loopback service

```
nazo-state-server
nazo-state-server ./db
nazo-state-server ./db --ack-after-write yes
nazo-state-server ./db --appendfsync always
```

A directory enables the native binary WAL. Without one the server runs in memory.
Optional `--appendonly yes|no` must agree with the directory. The server rejects
the former positional `write` mode. Positional `sync` still selects `always`.
Inspect effective startup settings with `CONFIG GET`. They cannot be changed
on a running WAL. These options apply only to the TCP service.

**Upgrading an existing deployment.** The directory default is now
`--appendfsync everysec --ack-after-write no`, including when reopening an
existing WAL. Set `--appendfsync always` before restarting to retain the previous
directory guarantee. If you previously selected `everysec` and relied on the
OS write completing before the reply, add `--ack-after-write yes`.

| appendfsync | ack-after-write yes | ack-after-write no |
| --- | --- | --- |
| everysec (default) | Wait for the OS write | Reply after ordered queue admission and publication (default) |
| always | Wait for the synchronized contiguous prefix | Same guarantee, effective setting is yes |
| no | Wait for the OS write (default for this policy) | Reply after ordered queue admission and publication |

Early replies are optional even when enabled. Once queued frame capacity plus
accounting overhead reaches 1 MiB, the current connection waits for its
written prefix at the end of that turn. Other connections can still run.
The writer drains one batch while the next fills. Each queued batch is
limited to 64 MiB of charged frames, except that a single larger legal
transaction can occupy a batch alone. Overflow fails admission before
publication rather than blocking under shard locks.

With early replies a process crash or a later I/O error can lose acknowledged
changes. This matters for ordinary `MIGRATE`, which can delete the source
key once the destination acknowledges `RESTORE`. Select `always` on the
destination if that acknowledgement must confirm durable storage.
`WAIT` confirms replication progress and does not guarantee a disk sync.

A failed journal blocks subsequent mutations with MISCONF. OS writes
alone do not protect against host failure. A dedicated timer synchronizes dirty
written prefixes about once a second in `everysec`, including after traffic stops.
Appending can continue during this sync. Only the written prefix captured
before it started is certified. Slow I/O can extend that interval. With `no`, use `NZSYNC` for an explicit
durability boundary. A barrier covers prior admitted writes across connections,
including those acknowledged before the OS write. After quiescing commands,
normal TCP shutdown also completes and synchronizes this admitted prefix,
even if a reactor has not submitted its last group yet. `SHUTDOWN FORCE`
can still stop the server after a persistence error.

On the ordinary WAL the server reserves frame order under the affected shard
guards and publishes in memory. I/O can be shared across connections. A
reader can see an unacknowledged change, even one that will be lost on failure.
Reads and failed conditions that make no change take no ticket and do not
confirm the observed write. A later ticket cannot bypass a gap in the confirmed prefix.

A pipeline runs in connection order. Each transaction retains its own atomic
frame. A batch of commands is not an atomic transaction. A terminal I/O failure
fences the store until reopen. Pending replies may be lost when the connection
closes. Closing a connection or suppressing replies does not cancel admitted
WAL writes. Complete unacknowledged frames can survive recovery, so check the
recovered state before retrying non-idempotent operations.

NZSYNC confirms the captured prefix on stable storage. NZCHECKPOINT
installs a durable checkpoint. Both take no arguments and fail in Memory.
An explicit barrier ends the current admission turn. A failed barrier does
not admit a pipelined suffix on that connection.

### Embedded batch APIs

Native callers use `PersistentStore::ordered_batch` with distinct keys in caller-defined positions. The callback can inspect the latest value at a position, set a change, alter an expiration and finish each logical command. A callback error discards the staged group before journal admission. Store callbacks must not re-enter the store.

An embedded batch keeps the affected keys locked until the WAL write completes
for `WriteStore` or synchronization completes for `DurableStore`. Only then do
the staged changes become visible together. Each mutating command has its own
frame, so recovery after an interrupted batch may retain a prefix of commands.

For example, this embedded group writes a document and its version in one recoverable frame. The second frame marks the job ready. The call returns success after both frames are synchronized.

```rust
use nazo_state::{Change, DurableStore};
use std::{io, path::Path};

fn publish_job(dir: &Path, document: Vec<u8>) -> io::Result<()> {
    let db = DurableStore::open(dir)?;
    db.ordered_batch(&[b"document", b"version", b"status"], |batch| {
        batch.set(0, Change::set(document))?;
        batch.set(1, Change::set(b"1".to_vec()))?;
        batch.finish_command()?;
        batch.set(2, Change::set(b"ready".to_vec()))?;
        batch.finish_command()
    })
}
```
