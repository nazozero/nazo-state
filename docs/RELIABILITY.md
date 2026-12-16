# Instance-level reliability

The default `ByteStore` is memory-only. The existing `DurableStore` and server
directory argument retain Sync-before-publish. `WriteStore` is a separate,
explicit instance type using the same transaction frames and recovery format.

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

Checkpoint takes one upgradable read guard per shard, in shard order. This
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
nazo-state-server 127.0.0.1:6379 64             # Memory, unchanged
nazo-state-server 127.0.0.1:6379 64 ./db       # Sync, unchanged
nazo-state-server 127.0.0.1:6379 64 ./db sync  # explicit Sync
nazo-state-server 127.0.0.1:6379 64 ./db write # explicit Write
```

`NZSYNC` confirms the captured completed prefix and replies `+OK`; `NZCHECKPOINT`
performs the existing durable checkpoint. Both take no arguments and return an
error in Memory. These are Nazo extensions, not claims of Redis `WAITAOF`
compatibility. A pipeline executes commands in connection order. On storage
failure, the current command receives `-MISCONF`, the connection closes, and its
unexecuted suffix is suppressed; other connections cannot bypass failed health.
Already successful Write replies remain Write confirmations.

The same inline reactor, connection limit, frame/output budgets and slow-client
timeout apply. Write I/O, explicit barriers and checkpoint can still block the
reactor and unrelated clients. This candidate adds no I/O-isolation mechanism.

### Explicit ordered groups

The ordinary `write` and `sync` service modes admit commands sequentially on each connection. They preserve the failure-prefix rule above. Four additional modes let applications select a different admission or visibility contract.

| Service mode | Visibility to another reader | Successful mutation reply | Failure in an admitted group |
| --- | --- | --- | --- |
| `write-group` | After the complete group write | After OS write and publication | Complete unacknowledged frames can survive |
| `sync-group` | After the group synchronization | After synchronization and publication | Complete unacknowledged frames can survive |
| `write-published` | May precede the OS write | After OS write and publication | An observer may have seen a value that recovery loses |
| `sync-published` | May precede synchronization | After synchronization and publication | An observer may have seen a value that recovery loses |

These four modes can gather input already queued on the socket. When a receive fills its requested quantum and this is the only connection currently admitted to its reactor, the reactor samples `FIONREAD` once. A positive result permits one more nonblocking receive bounded by the queued byte count, the remaining 256 KiB of unconsumed input and the aggregate frame limit. An empty or unavailable hint consumes no receive buffer. An additional connection on the same reactor retains the ordinary receive turns so a pipelined writer cannot claim this extra input turn ahead of its peer. New arrivals can still wait for an in-progress storage operation.

In these modes the server may admit a prefix of complete commands already buffered on one connection. State-dependent commands run in connection order against their staged predecessors. Each mutating command retains its own ordinary recovery frame. Duplicate keys in one MSET or DEL obey the normal single-command rules. A control command, including NZSYNC, NZCHECKPOINT, MULTI or QUIT, ends the group. A partial or malformed frame remains for the regular decoder. Replies are returned in order. On storage failure the connection receives MISCONF and closes. Some or all mutations in the admitted group may be present on reopen, including mutations following the first command without a success reply. Subsequent groups never execute. In the two group modes, completed nonmutating replies before the first WAL frame can still be returned. Applications retrying nonidempotent commands after a disconnect must reconcile their state.

The server caps collection at the remaining command budget (64 per turn) and 64 key references. It looks ahead up to 256 KiB of additional input already buffered on this connection. It checks provisional reply and encoded payload budgets of 256 KiB after each command. Writers also check the capacity of owned row values still awaiting publication against that limit. One complete legal command or reply can cross a budget. Large replies and the original values of affected rows can coexist with staged data during I/O. Published stores allow 256 outstanding allocation units per instance. Each frame reserves one unit per 108 bytes of payload capacity, rounded up and clamped to one through four. This permits 256 tiny frames or 64 frames larger than 324 bytes, with mixed sizes sharing the same budget. The units count queued and in-flight I/O. A leader can notify waiters that I/O has completed before releasing the completed frame buffers. Process memory also includes these buffers and the batches that callers are preparing or holding while waiting for admission. A caller at the limit may wait for I/O while it still owns its affected guards. Neither TCP nor the native API imposes a fixed bound on the size of an otherwise legal single value beyond its existing limits.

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
