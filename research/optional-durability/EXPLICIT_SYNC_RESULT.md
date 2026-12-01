# A2 explicit synchronization: implementation and correctness handoff

This is one independent candidate based on
`925a0e7b12674ee8a19c16886a885c6c44a4b1a5`, following
[EXPLICIT_SYNC_PLAN.md](EXPLICIT_SYNC_PLAN.md). It implements one policy choice
inside the existing AsyncCommitter. It does not revise the frozen v4 source,
results, or unresolved memory-regression conclusion. No performance workload
was run by the implementation/review task.

## API and exact guarantee

```rust
use nazo_state::{AsyncOptions, AsyncStore, AsyncSyncPolicy};

let options = AsyncOptions {
    sync_policy: AsyncSyncPolicy::OnBarrier,
    ..AsyncOptions::default()
};
// AsyncStore::<K, V>::open(path, options)?
```

| Operation | EachBatch, the unchanged default | OnBarrier, explicitly selected |
| --- | --- | --- |
| Successful mutation | Early atomic memory publication plus FIFO admission | Same |
| `Receipt::wait_written()` | Wait for complete OS write | Same; does not request sync |
| `Receipt::wait_durable()` | Wait for the receipt's fixed durable prefix | Request and wait for that fixed prefix |
| Public `AsyncStore::barrier()` | Return a fixed prefix receipt | Capture A and request its sync, return immediately |
| Internal read/all-Keep fence | Capture A without a redundant record | Same; does not request sync |
| `status()` | Observe progress | Same; does not request sync |
| Credit release | After successful sync and owned-buffer release | After successful write and owned-buffer release |
| `finish()` | Confirm A captured at the call | Request and confirm that fixed A; admission stays open |
| `close()` / Drop | Drain, synchronize and join | Drain, perform final sync and join |

The new `sync_policy` field requires existing explicit `AsyncOptions` literals
to name the policy or use `..AsyncOptions::default()`. This branch's existing
fault-driver example uses the latter and keeps EachBatch. It is not silently
changed to a weaker policy.

With OnBarrier, a healthy queue's `pending_records` equals A−W, while EachBatch's
equals A−D. Byte accounting still charges allocation capacity plus the 20-byte
header, including the current batch until its respective release point. The
16 MiB/4096 defaults **do not bound OnBarrier's A−D gap, its age, kernel dirty
memory, total RSS, or WAL disk use**. Without a caller's durability request,
D may remain unchanged indefinitely while Write operations continue. Data
after the last confirmed D may be lost on machine/power failure. OS background
writeback can retain more than D; it does not establish an API confirmation.

The implementation has no online checkpoint. ENOSPC and delayed I/O errors
remain real product failures: they poison further admission and ordinary reads,
wake waiters and require closing/recovery. Faster credit return is not a disk
capacity or availability solution. Waiting after early publication still does
not acquire DurableStore's sync-before-publication visibility contract.

## Why the scheduling rule is sufficient

The single worker owns all Journal I/O. A is assigned under the original FIFO
mutex while producers still hold their native shard locks; dependency order and
atomic transaction framing are unchanged. An extracted batch has a fixed end
ticket. Write success alone advances W. Sync success alone advances D to that
fixed end; errors cannot manufacture or extend either confirmation.

R is the maximum explicitly requested durable ticket. A request already
covered by D returns immediately. Otherwise a valid durable waiter or public
barrier increases R and wakes the worker. Internal read/no-op fences do not
touch R. Under one mutex, validation and R publication cannot lose a wakeup
against the worker's condition-variable sleep.

When `D < R <= W`, the worker selects synchronization of the current fixed W
before later queued work, including an otherwise idle writer. After publishing
W and releasing OnBarrier credits, the worker checks the requested target under
the state mutex before deciding to sync. Any `R > D` causes sync of that completed finite batch **even if
newer requests have moved R beyond its end**. A later A or R cannot change the
in-flight sync target. If a request arrives just after that guard, the next loop
services it; it cannot be lost by the earlier decision.

Because R is a maximum rather than a set of individual waiters, a newer request
beyond W may cause an already-written older ticket to wait through one current
or subsequently selected finite batch. The batch-end rule then forces sync and
serves that older ticket, regardless of further admissions. This is a bounded
scheduling dependency, not a wall-clock guarantee: an OS write/sync can block.
A ticket not yet written must additionally wait for the finite batch containing
it. Tracking a minimum unresolved waiter to avoid this possible extra batch is
outside this deliberately limited change.

EachBatch still writes, publishes W, syncs, releases its buffers/credits and
publishes D. OnBarrier releases buffers before publishing W and their reusable
credits. The writer never takes store shard locks and never holds the queue
mutex during filesystem I/O. Native values cannot escape through the WAL queue.

On partial write, W remains conservative for the failed batch. On failure or
panic after write, W survives and D does not advance. Previously established
W/D is checked before subsequent failure, exactly as in A1. Failed workers keep
the Journal/directory lock until the owner closes. Drop closes admission, drains
remaining accepted records and syncs the final prefix; callers use explicit
finish/close to receive errors.

## Finite verification

The pinned Rust 1.100.0 toolchain and `/workspace` test directory were used under
`/tmp/nazo-state-round5-timing.lock`. All requested gates passed on their first
run; no correctness repair or optimization search was needed.

| Gate | Outcome |
| --- | --- |
| `cargo test --offline --all-features` | Passed |
| `cargo test --offline --release --all-features` | Passed |
| `cargo test --offline --no-default-features` | Passed |
| `cargo clippy --offline --all-features --all-targets -- -D warnings` | Passed |
| `cargo fmt --all -- --check` | Passed |
| Original Store, Committer, Journal and DurableStore source bytes | Identical to A1 |

[Command receipts and pinned source hashes](validation/explicit-sync/gates.json)
and [suite counts/source-preservation receipt](validation/explicit-sync/summary.json)
retain the exact evidence. The ignored test entries are named there; several
are subprocess fixtures rather than stand-alone tests. This does not claim the
external directory-sync acceptance script was newly run.

The new deterministic backend tests establish:

- With a one-record/21-byte budget, eight complete writes return their credits,
  reach W=8 and keep D=0 with zero successful `Journal::sync` calls after open.
  The before-sync gate is never entered. An idle explicit barrier then reaches
  the gate and performs one real sync, advancing D to 8. Finish/Drop adds no
  redundant sync after that already-confirmed prefix.
- A write is gated before W publication, then R is advanced from 1 to 129 while
  later records are admitted. The first sync still stops at W=D=1 with A=129.
  The old receipt completes while the writer is held before processing the
  later backlog; the later durable waiter remains blocked. A second batch/sync
  completes the remaining prefix.
- Dropping an idle OnBarrier writer at W=1,D=0 reaches the real final-sync path,
  joins the worker, and leaves D=1 with a recoverable frame. Queued Drop preserves
  FIFO and confirms all 128 test frames under both policies.
- Actual read-only-descriptor write failure, worker panic, failure after write,
  and preservation of an older durable receipt are exercised under both
  policies. A live failed handle still excludes a second directory owner.

Full-store tests also run dependent concurrent transactions under both policies,
then reopen through the common durable recovery path. Another full-store test
checks read/all-Keep receipts without sync, active public barrier without calling
wait on its returned receipt, and final close/recovery of a subsequent Write.
Existing Journal CRC/torn-tail tests and strict-path process-kill integration
tests remain in the full suites. These unit tests are not new physical power-cut
evidence and do not replace the separately planned A2 process-kill oracle.

## Handoff and limits

The harness must compare EachBatch and OnBarrier in the same new frozen ELF,
with policy recorded in every result. Write-only/Async request windows must not
accidentally call active public barriers; status sampling is passive. Final
finish/drain must still be measured separately and perform the deferred sync.
Policy samples remain separate from v4. The independent reviewer has checked
the worker/wait/barrier/drop and credit-release rules against the frozen source.

Correctness gate completion permits the finite planned policy experiment. It
does not establish a throughput win, no memory regression, bounded long-term
disk use, a hard loss window, or production adoption. The original strong
persistence target and the unresolved pure-memory paired regressions remain
separate acceptance requirements. This implementation removes a demonstrably
unrequired *request-window sync policy* for explicitly weaker guarantees; it
does not claim that every remaining computational or physical cost is minimal.
