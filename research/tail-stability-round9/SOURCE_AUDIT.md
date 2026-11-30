# U9 source and causal audit

## Fixed inheritance and ownership

This audit inspected the remote issue bodies, their latest comments and the
following immutable sources. It does not reinterpret the earlier runs as tests
of the new combined source.

| Track | Fixed identity | What is inherited |
| --- | --- | --- |
| U8, #51 / draft #56 | `d97179f6e91dece403cab8a4dd0498abdec0f0fb` | 86 complete observations, seven missing durability receipts, rejected upgradable-checkpoint candidate, no completed software profiles |
| F8, #42 / draft #52 | `cb6b816923bd6f074599e7eda7afed3dea2df7d5` | Complete engine with transaction first-location reuse, conservative atomic TTL summaries, P7 rejected-value Drop and F8 retirement-array reuse; no general performance promotion |
| P8, #33 / draft #53 | `59527a8b240287a2d679ae6d805c5463b75e9806` | Complete normal/scheduler diagnostics and a 6-addition/1-deletion F8 patch for reverse release at two normal transaction exits; hotspot benefits and disjoint counterexamples both retained |

P8 is newer than the P cut recorded in the F8 report. Its production branch root
still contains C1, while the measured C2 and the F8 receiver patch are separate
artifacts. Reading only the branch-root `src/store.rs` would miss the delivered
reverse-release experiment.

Proposed division of responsibility:

- **P:** transaction retirement ownership, acquisition/release order, overlapping
  shard admission and the existing reverse-release candidate. U may measure that
  exact patch as an explicit intervention; U should not independently replace
  these mechanisms or claim their earlier results as U results.
- **U:** fixed-arrival queue propagation, per-operation timing and scheduler
  correlation, checkpoint blocking scope, independent repetition, and evidence
  that separates these causes from environment effects.
- **S:** journal frame encoding, write/writev, group commit, synchronous
  acknowledgement and fault/recovery guarantees. Any U checkpoint guard-lifetime
  change must preserve and be reviewed against these guarantees.
- **F:** receiver integration and final complete-path decision. A clean patch
  application or previous correctness gate is not a new F performance result.

P's exact receiver artifact is
[f8-normal-reverse-release.patch](https://github.com/nazozero/nazo-state/blob/59527a8b240287a2d679ae6d805c5463b75e9806/research/33-full-engine-round8/candidates/f8-normal-reverse-release.patch).
Its SHA-256 is
`b431dde9641ff46c6c1339f9dd7a31198d115797cdd1f9d0ec4d48fbefa11945`.
P's [handoff](https://github.com/nazozero/nazo-state/blob/59527a8b240287a2d679ae6d805c5463b75e9806/research/33-full-engine-round8/F_HANDOFF.md)
and [diagnostic interpretation](https://github.com/nazozero/nazo-state/blob/59527a8b240287a2d679ae6d805c5463b75e9806/research/33-full-engine-round8/audit/DIAGNOSTIC_FINDINGS.md)
are required alongside the patch, especially their disjoint-path counterexamples.

## The quoted mixed20 runs did not execute checkpoints or transactions

The specific 0.372–44.204 ms range comes from `mem-mixed20-nazo-r0/r1/r2` in
U8's `results/comparators.jsonl.gz`. Each has 150,000 measured calls, four workers,
15,000 offered calls/s, ten measured seconds, one second of continuous-schedule
warmup, 8,192 keys, 64-byte values and 256 shards. All reads/complete payloads
passed. The recorded configuration has `checkpoint_ms=0`, `maintenance_ms=0`,
`hot_percent=0`, `spin_ns=0`, and `engine=nazo`.

The [frozen U8 harness](https://github.com/nazozero/nazo-state/blob/d97179f6e91dece403cab8a4dd0498abdec0f0fb/research/tail-stability/bench/src/main.rs)
has the following actual execution paths:

| Path | Executed work | Excluded cause for these particular memory runs |
| --- | --- | --- |
| `Engine::apply`, read | `Store::read`, full payload comparison | No transaction and no durable health/commit path |
| `Engine::apply`, write | Allocate new value, `Store::insert`, synchronously drop returned old value | One routed shard, no all-shard checkpoint, no transaction retirement array |
| Background creation | Runs only when checkpoint/maintenance interval is nonzero | Both intervals are zero and both recorded background arrays are empty |
| Pacer | Absolute arrival, per-worker FIFO, `thread::sleep`, no spinning | Sleep/wake lateness and predecessor backlog remain charged |

Consequently, a checkpoint write lock or a multi-key transaction cannot be the
direct dynamic cause of those three historical runs. A link/layout change can
still affect machine code elsewhere; this exclusion is not a claim that two
different executables have identical normal-path performance. Checkpoint and
transaction costs require separate, explicitly activated experiments.

### Independent re-extraction from the retained receipts

Values below are extracted directly from each run's `measurement.metrics`, not
from a rounded chart. A = arrival-to-finish; Q = arrival-to-start; S =
start-to-finish. Quantiles are marginal distributions and must not be subtracted
to construct an operation or a causal percentage.

| Run ID | A P99, ms | Q P99, ms | S P99, µs | S P99.9, µs | S maximum, ms | Late starts >1 ms | Warmup backlog, ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `mem-mixed20-nazo-r0` | 44.204031 | 44.171263 | 7.211 | 92.671 | 37.978111 | 5,794 | 0.011029 |
| `mem-mixed20-nazo-r1` | 0.371711 | 0.365055 | 10.679 | 75.711 | 3.708927 | 754 | 0.004617 |
| `mem-mixed20-nazo-r2` | 19.759103 | 19.759103 | 1.513 | 55.967 | 12.140543 | 5,451 | 53.681733 |
| `mem-mixed20-kevy-r0` | 0.760831 | 0.756223 | 2.525 | 24.783 | 1.979391 | 1,088 | 0.010705 |
| `mem-mixed20-kevy-r1` | 0.692223 | 0.685567 | 13.511 | 60.095 | 1.995775 | 1,165 | 1.688532 |
| `mem-mixed20-kevy-r2` | 1.036799 | 1.034751 | 1.841 | 36.351 | 1.629183 | 1,521 | 0.003671 |
| `noop-15000-r0` | 51.806207 | 51.806207 | 0.792 | 18.671 | 1.858559 | 6,163 | 2.292246 |
| `noop-15000-r1` | 1.326079 | 1.321983 | 0.783 | 19.039 | 2.578431 | 1,842 | 0.019205 |
| `noop-15000-r2` | 0.582655 | 0.581631 | 0.727 | 13.215 | 1.261567 | 1,001 | 0.005738 |

Nazo r0's late population is concentrated in scheduled one-second windows 6 and
7: their A P99s are 40.730623 and 123.076607 ms, with 2,030 and 3,071 late starts.
R2 has a 53.681733 ms warmup overhang, with additional spikes in windows 2 and 6.
The largest window-2 S observation is 1.994751 ms while its A P99 is 95.158271 ms.
This locates a large delay before the current API invocation, but does not tell
whether its initial cause was a previous API stall, timer wake, runnable delay,
host descheduling or harness work.

The three Nazo worker-cohort CPU values are 19.479213, 15.018553 and
19.690013 µs/completed call. These include pacing and measurement. Each worker
records roughly 31,000–37,000 voluntary context switches. Because the loop sleeps
before most requests, these counts cannot be called lock park counts. P's
closed-loop transaction-switch evidence cannot be transferred to this pacer.

The noop observations establish that the environment/generator can produce long
arrival delays without an engine. They do not prove that every Nazo delay came
from that cause; the noop and engine calls were not simultaneous matched events.

## What new timing must distinguish

Retain worker ID, operation ID, scheduled arrival, previous API completion,
pacer entry/return, API start/end, role/key, and relevant diagnostic counters.
The previous-completion timestamp must cross the warmup boundary. That permits
an exact timeline decomposition of predecessor backlog, between-call work and
post-arrival wake/dispatch delay. These are elapsed segments, not yet intrinsic
engine, kernel or host causes.

Per-operation thread-CPU or scheduler measurements belong in a separately
identified diagnostic build/pass. They must not be used to promote an
instrumented version over an uninstrumented one. `/proc/.../schedstat` intervals
and thread-CPU snapshots have read/update boundary uncertainty; wall minus CPU
minus runnable delay is not an exact blocked-time measurement. Hardware PMU or
cache-coherence causes remain unclaimed without actual available measurements.

For locks, first activate one cause at a time: no background, gated checkpoint
encoding, actual checkpoint I/O, selected-shard transaction, and disjoint
control. Keep the offered schedule fixed, drain every request and retain all
unfavorable runs. A lower offered rate, spin pacing, hidden drain or asynchronous
retirement would not satisfy the research objective.

## Deterministic lock-scope tests

`tests/u9_blocking_causes.rs` uses the production source files via `#[path]` and
`include!`, with no changes to those source files and no unsafe layout access.
The one test-local durable helper exposes synchronous `try_read`/`try_write`
observations. Each successful probe guard is dropped in its own statement before
the next mode is attempted, so the probe does not block itself.

F8 source identities inspected before any proposed patch:

| File | SHA-256 |
| --- | --- |
| `src/store.rs` | `7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae` |
| `src/durable.rs` | `c8b6599b0ef9a7fcc3e88e37b1888ab412e4ec213b18ba54095d438b148a4c83` |
| `src/commit.rs` | `f2bfb453b4814b47f85c7d0e4a1f2be35b0ea432eaa49484abde9ab798a280f6` |
| `src/journal.rs` | `24b4544f0ef929ca688fe9eb210716809c1e836a78d1a7de12f3f4968a311a45` |

The tests establish:

1. An actual gated `Serialize` callback is entered after checkpoint has acquired
   every shard. All sixteen shards then deny both probe modes; a real unrelated
   public read runs after release, and the actual checkpoint subsequently
   recovers exact payloads.
2. A gated, Keep-only, two-key transaction owns write guards for its two selected
   shards. Both modes are denied there and admitted on the other two shards; a
   real unrelated read completes while the gate remains closed. A competing
   reverse-key-order writer observes the pair only after the reader's final
   access. The pre/post read transactions observe coherent generations, preserve
   native buffer addresses, invoke each callback once and destroy each non-Clone
   native value exactly once. Old values are destroyed before the writer returns.

Channel timeouts bound a missing positive witness or a broken test. A thread
started notification is explicitly not proof that it reached a lock. Exclusion
comes from the direct probes at the held callback/serialization cut. A release
guard opens every gate during assertion unwinding, avoiding an intentional
blocked thread trapping the test runner.

Only the named U9 tests should run for this check; included historical unit
tests need not be repeated:

```bash
cargo test --features persistence --test u9_blocking_causes u9_
```

Negative controls must use disposable copies, not the shared branch:

- Change checkpoint's `.map(|s| s.0.write())` to
  `.map(|s| s.0.upgradable_read())`. The all-shard read-admission assertion must
  fail immediately. This mutation is a valid alternate reader policy; its
  expected failure distinguishes the policy under investigation, not data
  corruption.
- In `Store::transact`, change `for id in order` to
  `for id in 0..self.shards.len()`. The disjoint-admission assertion must fail
  immediately. This models accidental all-shard transaction exclusion while
  leaving the public transaction operation intact.

At initial audit authoring these tests and negative controls were **not yet
executed**. The integration owner must attach actual build/test receipts and
updated source identities; this document is not a test-pass certificate.

## Review of a prospective checkpoint ownership transfer

The rejected U8 upgradable-read patch allows reader competition throughout
encoding and synchronization. Its CPU and tail counterexamples remain valid.
The prospective U9 mechanism is different: retain the original exclusive
snapshot phase, then remove shard exclusion during I/O after transferring
ordering responsibility to the existing journal owner. It adds no per-record
state, background worker or ordinary-path protocol.

The required ordering is:

1. Acquire the entire shard set in the existing global order and encode a
   consistent snapshot. All borrowed `Operation<&K, &V>` values must cease to be
   used before any guard is dropped; explicitly dropping their vector makes
   that boundary reviewable.
2. While the full shard set is still held, lock committer state, verify health
   and an empty pending queue, and wait for journal availability if an earlier
   checkpoint still owns it. Recheck health and preconditions after every wake.
3. Take the journal and construct the existing fail-closed `Leadership` guard
   **before** invoking the internal FnOnce guard-release closure.
4. Drop all shard guards. Only the owned bytes and unique journal handle are
   needed for temp-file writing, checksum, sync, rename and directory sync.
5. Finish through the existing leadership path, restoring the journal and
   notifying followers. A checkpoint does not advance mutation-ticket numbers.

### Why new appends cannot overtake the snapshot

A writer always retains its affected shard locks while it serializes, enqueues
and waits for its durable ticket. After snapshot detachment it may acquire a
shard and enqueue, but the journal is unavailable until the snapshot has been
installed and synchronized. It cannot flush, publish or acknowledge early.
The next append therefore targets the new journal after the snapshot.

A second checkpoint cannot hold all shards while any queued/unfinished writer
retains one. Consequently, when it has acquired the full set, all earlier
writers have already published and its snapshot includes them. If a previous
checkpoint alone still owns the journal, the second can wait without deadlock:
the journal owner no longer needs any shard. No path may acquire shards while
holding journal leadership after the release boundary.

This changes the scope of checkpoint serialization. Snapshot phases remain
mutually exclusive, and journal I/O remains singly owned; a later snapshot may
be encoded while an earlier snapshot's I/O is finishing. Documentation must not
continue to promise exclusion of every other checkpoint/callback throughout
I/O. Existing no-reentry and no-serialization-mutation rules remain unchanged.

### Failure and lifetime obligations

- Releasing guards **before** taking journal leadership is incorrect: a writer
  could append/ack before snapshot replacement and its durable update be lost.
- Creating `Leadership` **after** the release closure leaves an unwind window
  that can lose the journal owner. Construct it first.
- Checking health only before a condvar wait is insufficient. An earlier
  checkpoint can fail and wake the waiter; it must then fail closed.
- On I/O error or unwind, the existing failure flag, pending-clear, ownership
  restoration and notification must apply to all queued followers. No new
  publication or success acknowledgement may occur. Read health checks retain
  their existing point-in-time contract; no stronger future-failure guarantee
  is implied.
- TTL observations still use the snapshot's original wall/monotonic pair and
  absolute deadlines. Expiration/sweep after guard release may remove residents
  but cannot invalidate the already owned encoded bytes; recovery still expires
  entries by their stored deadlines. The snapshot must not retain references
  into those records.
- Native serialization failure before leadership transfer remains non-poisoning
  and releases all guards. No new user code should run inside journal leadership
  except the internal non-user guard-release closure.
- Queued writers can now hold a subset of shard locks during checkpoint I/O.
  Reads on those shards can still block. The change therefore removes global
  checkpoint exclusion, not all checkpoint-related read delay.

No logical counterexample was found within those invariants. This is a source
review, not yet a correctness or performance acceptance. Targeted tests must
pause immediately after detachment, prove unrelated reads and writer staging
can progress without publication/ack, start concurrent checkpoints, inject a
leader failure and verify every waiter terminates without acknowledging lost
data. Recovery must include both snapshot and subsequent completed writes.

Even with no added ordinary-path source work, link/codegen changes, increased
queue residency, different CPU overlap and partial-shard writer blocking remain
measured questions. This candidate cannot explain or retroactively repair the
historical memory-only mixed20 runs.
