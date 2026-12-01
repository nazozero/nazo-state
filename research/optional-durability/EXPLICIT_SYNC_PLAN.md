# A2: explicit synchronization, fixed before implementation

Date: 2026-12-01. Independent branch:
`research/optional-durability-explicit-20261201`, based on
`925a0e7b12674ee8a19c16886a885c6c44a4b1a5`. This worktree does not alter the
frozen A1/v4 source, binaries, observations or adoption conclusions.

## One hypothesis and its cost

A1 exposes Write confirmation but still synchronizes every writer batch and
retains its admission credits until synchronization. An application explicitly
requiring only OS write completion may not need either cost during its request
window. A2 will test one minimal policy choice in the existing worker. It will
not add another engine, log format, queue, timer, periodic RPO promise or online
checkpoint. Store, strict DurableStore and Journal's existing methods remain
unchanged, except AsyncStore's explicit barrier forwarding and documentation.

`AsyncOptions::sync_policy` selects the public enum
`AsyncSyncPolicy::{EachBatch, OnBarrier}`. Default remains EachBatch, with its
old write → sync → release-credits behavior. OnBarrier writes ready FIFO batches
but synchronizes only when requested by `Receipt::wait_durable`, the public
`AsyncStore::barrier`, `finish`, `close`, or Drop. Opening/recovery retains its
existing synchronous I/O. A write error still fails closed immediately.

OnBarrier releases each batch's owned encoded buffers after successful write,
then publishes W and returns its byte/record credits under the state mutex.
Thus the queue bounds A−W (plus the current write), **not A−D**. The defaults
16 MiB / 4096 records provide no bound on written-but-unsynchronized records,
dirty kernel pages, WAL disk growth, total RSS, or time since last D. Choosing
OnBarrier explicitly permits loss of all unconfirmed work since D on machine
or power failure. Process SIGKILL evidence will not be labeled power-loss proof.

## Contract and sufficient worker rule

Let A, W, D be accepted, completely written and successfully synchronized FIFO
prefixes, and R the greatest explicitly requested durable ticket. Maintain
`0 <= D <= W <= A`, `R <= A`, and monotonic prefixes. Tickets remain borrowed
receipts tied to one open instance. A previously established W or D is checked
before a later error and is never revoked.

The internal `fence()` used for no-op/read dependency receipts only captures A;
it does not schedule synchronization. Public `barrier()` captures A and requests
that fixed prefix under the same state mutex. `wait_durable(t)` requests only t;
`wait_written(t)` never requests synchronization. `finish` snapshots A and waits
for that prefix without closing admission. Close/Drop close admission and drain
all accepted work with a final successful sync, or report/fail on the actual
error; Drop cannot return an error.

Before taking new work, the OnBarrier worker synchronizes an already-written
requested prefix (`D < R <= W`), including when the queue is empty. It snapshots
the existing W as the sync completion target. If a request arrives during a
write, the worker checks the request after publishing W, and synchronizes that
completed batch whenever `R > D`; it does **not** require the latest R to be no
greater than that batch's W. This is essential: continuous producers and newer
waiters may increase A and R, but cannot make an older waiter chase them. Sync
advances D only to the writer's fixed completed prefix, then wakes waiters.
Later queued records are handled in the next iteration. An already-written
target may be preceded by one currently or subsequently selected finite batch:
R stores the maximum request, so a newer target beyond W can mask the older
target at the next selection. The unconditional batch-end `R > D` check still
forces sync of that fixed completed prefix; further requests cannot extend it.

Single FIFO ordering, shard locks held through admission, full-transaction WAL
frames, and strict CRC recovery are unchanged. Therefore read-from and write
dependencies still precede their dependents in every confirmed/recovered
prefix. Releasing encoded buffers after W does not release native shard locks
early or make incomplete frames recoverable. It only stops retaining bytes
already owned by the OS, under the explicitly weaker persistence policy.

Failure during a partial batch does not advance W for that batch. Failure or
panic after successful write preserves W but does not advance D. The worker
still poisons admission, wakes waiters, discards retained buffers, and keeps its
directory lock until the live owner is dropped. No status read or failed
admission silently upgrades the requested durability contract.

## Required finite correctness checks

- EachBatch keeps its old queued+inflight-through-sync budget test.
- OnBarrier completes multiple writes with D unchanged and releases/reuses a
  one-record budget before any explicit synchronization request; A−D can exceed
  that budget. Native write is the only production operation on this path.
- An idle written prefix synchronizes on explicit barrier without a new record.
- While an old sync is gated, admit later records and request their higher
  prefix; the old waiter completes at its fixed prefix before those records are
  written, even though new work is queued.
- A pending request observed at a batch's end causes sync without waiting for
  the continuously growing latest A/R to be fully drained.
- Actual descriptor write errors and worker panic wake waiters, close admission,
  retain the directory lock, and do not revoke prior W/D, in both policies.
- Drop of an idle unsynchronized writer performs final sync; queued Drop still
  drains FIFO. Full-store dependent transactions recover atomically under
  OnBarrier as well as EachBatch.

All debug/release persistence tests, memory-only tests, formatting and Clippy
run under `/tmp/nazo-state-round5-timing.lock`, using the pinned toolchain and a
test directory on `/workspace`. One correctness repair round is allowed for a
concrete failure. No performance load is run by this implementation task.

After passing, freeze one commit and source receipt for independent review.
The harness owner will use one new ELF to compare both policies in the separately
fixed small matrix. These results must remain separate from v4 and cannot
replace the baseline's strong-durability or memory regression gates. A2 does
not claim the globally lowest possible physical cost, sustained disk-bounded
operation, or production adoption merely because avoiding sync is faster.
