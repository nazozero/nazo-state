# Optional durability: one core, separate publication and confirmation

Research [#67](https://github.com/nazozero/nazo-state/issues/67), branch
`research/optional-durability-20261201`, based on
`af3f425c13d345e168eddb91dec60ee53baee237`. Rust **1.100.0 / Edition 2024**.

This is an explicit experimental API, not a change to the default memory or
strong persistence contract. See `REPORT.zh_CN.md` for the measured result and
adoption decision; `PLAN.md` records the finite experiment before measurement.

## API contracts

| Entry point | Memory visibility | Successful confirmation |
| --- | --- | --- |
| `Store` | Original atomic publication | Memory only; no WAL |
| `AsyncStore::insert/update/transaction` | Original atomic publication after bounded FIFO admission | `Accepted { value, receipt }`; no write or sync promise |
| `receipt.wait_written()` | Publication has already happened | Complete ordered WAL frames through the receipt reached the OS |
| `receipt.wait_durable()` | Publication has already happened | A successful `sync_data` covers the receipt's complete prefix |
| Existing `DurableStore` | Sync finishes before publication | Original synchronous durable-on-ACK contract |

There is no runtime mode switch in the memory core or original strong commit
path. Write and deferred Sync are confirmations on the same receipt, not extra
engine implementations. Waiting on a receipt does not hold shard locks. A
receipt borrows its true owner and cannot be confused with a ticket from another
store or reopening. Diagnostic ticket integers start over at each open.

```rust
use nazo_state::{AsyncOptions, AsyncStore};

# fn example(path: &std::path::Path) -> std::io::Result<()> {
let store = AsyncStore::<String, Vec<u8>>::open(path, AsyncOptions::default())?;
let accepted = store.insert("message/1".into(), b"hello".to_vec())?;
// The application may forward now if it accepts the documented crash loss.
accepted.receipt.wait_written()?; // optional OS-write confirmation
accepted.receipt.wait_durable()?; // optional stable-storage confirmation
store.barrier()?.wait_durable()?; // fixed current prefix, not all future work
store.close()?;
# Ok(())
# }
```

Ordinary reads can observe unconfirmed memory. `read_with_receipt` returns an
observation and a prefix that covers its possible predecessors. All-Keep
transactions and no-op updates receive a covering fence without creating a WAL
frame. A fence may conservatively include unrelated concurrent work; it is not
a memory snapshot.

## Why the ordering is sufficient

The one existing `Store` still owns hashing, shard locking, native ownership,
TTL checks and all-or-none publication. Its `before_publish` hook performs:

1. Serialize the complete staged transaction while the original shard locks
   protect the observed versions. Encoding is fallible and does not mutate WAL.
2. Move the owned byte buffer into the bounded FIFO and assign one sequence.
3. Run the original publication and unlock path, then return `Accepted`.

If B observes an effect of A, B acquired the relevant lock after A published and
unlocked. A had already entered the FIFO before that unlock; therefore B's
record follows A. The single writer writes complete CRC-framed transactions in
FIFO order. Existing recovery accepts complete frames and discards only an
incomplete final frame. A recoverable prefix is closed under these dependencies.
This proof includes a Keep key used to decide a change on another declared key.
It does not require a per-key dependency graph, MVCC version retention, new
reader registry, or a duplicate in-memory engine.

The worker takes the currently ready batch, performs all frame writes, advances
`written`, synchronizes once, then advances `durable` and releases the batch's
admission budget. Requests that arrive during I/O become the next natural batch.
No timer, batching sleep, background scan of native values, or wait for future
arrivals is introduced.

This prefix proof must be re-established before combining early publication
with S's parallel WAL lanes. S's strong design relies on a predecessor already
being durable before another transaction can observe it. Early publication
deliberately changes that premise; a higher independent lane's success cannot
by itself prove all observed predecessors durable.

## Errors, backpressure and memory bounds

`AsyncOptions` defaults to 16 MiB of encoded allocation capacity plus frame
headers, and 4,096 admitted records. Both budgets include queued and in-flight
batches until synchronization completes. At capacity, admission returns
`WouldBlock` before publishing any staged change. An oversized record returns
`InvalidInput`; serialization failure also prevents publication. A callback is
not retried by the engine, so an application must choose how to retry a fallible
operation with external side effects.

The bound describes WAL backlog, not total process RSS. Native stored values,
application allocations, allocator overhead and queue metadata are additional.
Each concurrent encoder is independently limited to `max_pending_bytes - 20`;
encoders execute only while holding at least one shard write lock. User-defined
serialization may itself allocate and is outside the engine's byte budget.
Queue allocation metadata is bounded by the record limit. The implementation
moves the encoded Vec to the worker without cloning the payload. Encoding is
still necessary for arbitrary native values and cannot safely be postponed to
read a borrowed value after a later update replaces it.

Once admission succeeds, a later background failure does not turn the successful
memory publication into a false "not applied" error. Receipts report uncertainty
for unconfirmed prefixes, status exposes the failed state, and new admissions
and ordinary reads fail. An already proven written/durable prefix remains
confirmed after a later error. The failed handle retains the directory lock
until it is closed, preventing another writer from opening the same directory
while the first handle is still alive. Partial writes are not retried from the
beginning of the frame after an I/O error.

`Drop` stops admission, drains accepted work and joins the writer, but Rust Drop
cannot return an I/O error. Use `finish()` or `close()` for explicit confirmation.
These operations may block on storage. Ordinary mutations perform no WAL file
I/O after open; open/recovery itself still reads and synchronizes files and
directories on its caller.

No finite wall-clock loss bound follows from an interval or queue setting.
During device failure/stall, durability can lag indefinitely; finite capacity
instead bounds how much additional work can be accepted. `accepted`, `written`,
`durable`, pending bytes and pending records are separately observable. Sampling
the remaining wait for a captured fence does not give the exact original
accepted-to-durable latency of every request.

## Preservation and limitations

- `src/store.rs` and `src/commit.rs` remain identical to the baseline. Existing
  `Journal::append_batch` is unchanged. Shared codec/recovery helpers are extracted
  from DurableStore; the wire format and directory ownership protocol are reused.
- Memory-only builds require no Serde and create no WAL worker. The existing
  strong wrapper does not instantiate Async state, queue, bounds or worker.
- Hash safety, full equality, transaction isolation, native lifecycle and exact
  TTL remain the original Store responsibilities. Arbitrary Hash/Eq/Drop panic,
  reentry or hidden mutation retain the existing exclusions.
- This first Async API does not implement online checkpoint. Its WAL can be
  opened by the unchanged DurableStore, which can checkpoint after Async closes.
  No implicit migration or background compaction is added.
- SIGKILL validates process-crash recovery while retaining OS cache. It is not
  a power-cut test. The filesystem and hardware must honor successful sync for
  a power-loss durability claim.
- All performance comparisons identify confirmation, visibility and transport.
  Weak confirmation gains are not submitted as replacements for S's strong
  persistence performance target. Official competitor distinctions are in
  `COMPETITOR_SEMANTICS.md`.

## Reproduction

`run.py build` produces frozen candidate and baseline harness binaries.
`run.py campaign` executes the finite paired screen, `run.py crash` checks the
external ACK ledger, and the independent `analysis.py` reconstructs per-run
counts, quantiles and comparisons from recorded outputs. Exact commands and
artifact hashes are recorded with the results. `faults/run.py` runs actual
write/sync interposition and verifies that ordinary request threads do not issue
the intercepted WAL calls. All builds and measurements cooperate through the
project's existing timing flock; this is not evidence of physical isolation.
