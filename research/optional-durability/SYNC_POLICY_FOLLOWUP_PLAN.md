# Explicit synchronization policy: finite follow-up before its measurements

## Question and fixed implementation boundary

The completed screen separates memory acceptance, ordered write completion and
durable confirmation. Its single-caller Write path still waits behind the
background worker's synchronization of each ready batch. The finite question is
whether performing only the work required by the requested confirmation removes
that extra physical cost. No existing result, strong Sync target, queue size or
measurement window is replaced or tuned.

The implementation is developed in the independent
`/workspace/scratch/aa65c106dd42/nazo-state-explicit` worktree. The main repository,
all v4 source inputs and its ELFs remain unchanged. The private follow-up harness
will reference the new worktree as one path dependency; it will not copy an
engine implementation. Both policies run from one new frozen ELF. Its source
commit, complete before/after source manifest, original harness SHA-256 values,
generated patch and ELF identity are recorded before observations begin.

The proposed public API is `AsyncSyncPolicy::{EachBatch, OnBarrier}` and the
`AsyncOptions.sync_policy` field. Default remains EachBatch. Queue limits remain
exactly 16 MiB and 4096 records, with the original sharding/hash/key/payload setup.

| Policy | Ordinary accepted or Write request | Owned queue credits | Durable confirmation |
|---|---|---|---|
| EachBatch | Existing ready-batch write and sync policy | Returned after sync, preserving the previous implementation | Worker syncs ready batches; receipt waits retain their existing contract |
| OnBarrier | Accepted does not require I/O; Write waits only for the ordered write prefix | Returned only after a successful write and release of the owned batch buffers | An explicit barrier or durable receipt wait requests sync of its fixed prefix; finish/close/Drop also request and complete final sync |

For OnBarrier, the byte/record limit constrains the live queued/in-flight owned
data, corresponding to the accepted-minus-written prefix. It does **not** bound
accepted-minus-durable records or a crash-loss time window. Durable lag can grow
without a finite bound if the caller never requests a durable fence. The credit
return point necessarily accompanies this policy change; the comparison does
not present it as an unrelated queue-size optimization.

`AsyncStore::barrier()` captures a fixed accepted prefix and actively requests
that prefix's sync under OnBarrier. Internal all-Keep/read receipts remain pure
ticket capture; `wait_durable()` is what requests their durable confirmation.
The worker must honor a fixed requested prefix without chasing an unbounded
stream of later requests. Errors remain latched and truthful. EachBatch keeps
its earlier sync-before-credit-return behavior.

## The exact sixty-observation panel

Five cells, in this fixed order:

1. Write, one caller, 64-byte values.
2. Write, four callers, 64-byte values.
3. Write, one caller, 4096-byte values.
4. Write, four callers, 4096-byte values.
5. Async acceptance, four callers, 64-byte values.

Each cell uses both policies, separate throughput and full-latency passes, two
seconds per pass and three rounds: **5 × 2 × 2 × 3 = 60 observations**. This is
48 Write observations plus 12 Async observations. For each round, visit cells
in the above order, throughput before latency, then EachBatch/OnBarrier in
rounds 1 and 3 and OnBarrier/EachBatch in round 2. Preserve the existing seed
formula `1234567 + round * 1009` and the common four-CPU process budget. Only
pure writes are included. There is no host retry adapter in this panel.

The confirmation comparison is matched within each cell: Write means ordered
write completion for both policies; Async means memory acceptance for both.
Their subsequent retention behavior is labelled by policy. Neither path is a
replacement for the existing strict Sync visibility/durability contract.

## Accounting and non-intervening durability observations

Reuse the frozen v4 complete engine harness via a small recorded private patch.
Throughput retains its once-per-64-operation stop-flag check and no per-request
clock. Full API latency retains complete role histograms and the 100,000-sample
per-role P99.9 qualification gate. A low population remains null; the panel is
not extended to fill its tails.

Record successful writes, all rejected attempts, whole-process CPU including
the background writer, request and drain-inclusive rates/CPU, RSS/PSS sampled
every approximately 20 ms, and the actual accepted/written/durable watermarks.
The final `finish()` explicitly requests durability and its complete cost is
included in the drain-inclusive window. Initialization finishes its own durable
prefix outside measurement. All final values receive the existing full check.

The observer calls only `status()` during throughput and latency measurement.
It must not call `barrier()` or `wait_durable()` in a measured OnBarrier window,
because those calls would change the policy being studied. Report the sampled
and request-end `accepted - durable` and `accepted - written` gaps separately;
do not substitute bounded queue occupancy for durable lag. OnBarrier's durable
prefix is expected to stay at its initialized value during these ordinary-write
windows, and must reach the final accepted prefix after explicit drain. This
is an observed prefix gap and unsynchronized finite window, not a hard bound on
power-loss retention or a per-request durable-latency distribution.

Reject costs remain charged to CPU/success. The fail-fast Async accepted tail
is not represented as the latency of a logical request that eventually
succeeds. Matched-round policy ratios retain the individual values and
min/median/max over all three prescribed rounds; source generations are never
pooled with v4 or the host-backpressure follow-up.

## Four new process-kill observations

Use new IDs and the existing deadline-driven external ledger/recovery oracle,
with the new policy explicitly fixed to OnBarrier. The four cases are Async
and Write, each killed after 257 and 4097 complete observed accepted records.
The dependency chain still atomically updates the root and a unique child.

The writer samples status without requesting a durable barrier. Preserve all
complete accepted events, observed A/W/D, monotonic timestamps, partial trailing
bytes and the controller's kill-signal time. Require the target to be reached
and process exit to be SIGKILL. Recovery must retain every externally observed
written and durable prefix, contain complete transactions and the exact
dependency-closed resident count, and reject later orphans. Report the actual
missing accepted suffix and observed ACK-time span/age. In Write mode W must
cover each acknowledged ticket; no write acknowledgement is silently promoted
to durable acknowledgement. A flat D is recorded as such.

These are four new process-kill observations, not physical power cuts and not
replacements for the previous twelve crash cases. SIGKILL leaves OS cache intact.

For every new case, after the child has exited and **before the first recovery
open**, preserve a complete byte-for-byte snapshot of its original WAL directory.
Record each relative file name, byte length and SHA-256, plus the snapshot
manifest identity. The recovery oracle operates on a separate working copy of
that preserved pre-recovery snapshot. The original snapshot remains available
for independent frame/CRC and torn-tail inspection; verify its hashes again
after recovery. A recovery open is allowed to truncate its own working copy,
but can no longer erase the original tail evidence. This closes the disclosed
forensic limitation of the earlier twelve cases without altering their data
or adding a crash case.

## Required gates, resources and stop rule

No performance or crash observation starts until root reviews this plan and the
new core has passed its correctness gate: no implicit OnBarrier sync from
accepted/Write, correct empty-queue and active-queue explicit fences, fixed-prefix
completion under continuing production, bounded owned-memory credits,
truthful write/sync failures, transaction/recovery ordering, and finish/close
behavior. The implementation agent supplies its frozen commit/source hashes and
test receipts. Existing strong paths remain protected by their own tests.

After source/ELF freeze, ten short functional shapes cover each of the five
cells under each policy before the sixty formal observations. Validate full
values, write/frame counts, prefix order, mode-specific credit bounds,
OnBarrier's unsynchronized window and complete final durability. Functional
rates are excluded from performance results. A real correctness/accounting
failure blocks the formal panel rather than being explained away by throughput.

All builds, measured cases, crash observations and substantial analysis use
`/tmp/nazo-state-round5-timing.lock`. The controller's guarded lock checks at
least 6.5 GiB free space after acquiring the original lock and retains the same
lock through setup, measurement, drain and cleanup. Original `run_case` is reused
without changing v4 files. Only fresh owned data is disposable after receipts
are preserved. Timeout, resource exhaustion and partial output remain explicit
invalid observations. No duration reduction, queue tuning, selective rerun,
extra policy or additional cell is introduced after seeing the results.
