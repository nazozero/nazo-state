# Independent adversarial review of the fixed-cell kernel

Reviewer: `/root/concurrency_theory`. Date: 2026-11-29 (Asia/Shanghai).
The independent first-round theory report was frozen before this review read
implementation output from this concurrency track. No output from the separate
data-layout or expiry tracks was consulted. No hardware benchmark was run and
no implementation file was changed by this reviewer.

## Reviewed snapshot and disposition

Baseline engine: `306d40af3cbf2fa591ddc7735064078ce2000903`.
Checkout HEAD at review: `f44b7effd762804c10d841fc4be78a4e438c83f1`.
The kernel was uncommitted at the start of review, so exact file hashes identify
the reviewed implementation:

| File | SHA256 |
|---|---|
| `kernel/src/lib.rs` | `2aa5cfb9f6b21c8ecb96e74ebee396ff83d01e062fde2d05490413b2cfa5a106` |
| `kernel/src/bin/measure.rs` | `fda2e9b90944f94e06ffd0c23dcf7bf46bec9ebfd35b706f2306ecdeb80c00b6` |

**Disposition:** the SC variant has a defensible linearizability proof for its
restricted fixed-cell contract. The Acquire/Release variant is rejected as a
portable linearizable snapshot implementation: an IRIW history is allowed by
its memory orders and has no serial explanation. The timing denominator needs
correction before accepting throughput measurements. No result from this kernel
can establish a complete-engine improvement or an original algorithm.

| Finding | Severity / disposition |
|---|---|
| Acquire/Release snapshots admit inconsistent cross-reader ordering | Correctness blocker for that variant; concrete counterexample below |
| Per-worker local elapsed-time denominator can overstate wall-clock throughput | Measurement blocker before accepting the matrix |
| Sequential SC unlock/publication with partial transaction overlaps | Accepted under the stated proof assumptions; not itself a defect |
| Once-only callback, unwind rollback, checked generation exhaustion | Accepted for fixed `u32` cells; scope restrictions remain |
| Generation exhaustion after 2^31−1 commits per cell | Explicit semantic limitation; not production-equivalent |
| Callback re-entry absent from kernel documentation | Document prohibition; re-entry can deadlock |
| `Store` pair reads use exclusive transactions while `LockedCells` uses shared guards | Contextual comparison only; report separately from the equal-cell mechanism comparison |
| Sampled latency labeled with generic percentile/max column names | Label as sampled; cannot infer all-operation maxima or stable P99.9 from few samples |

## 1. Restricted specification used for the proof

There is a fixed array of valid indices, each holding a `u32`. A transaction
names a finite set of distinct valid indices, reads their values, evaluates its
callback once, and either replaces all values atomically or changes no value if
the callback unwinds before returning. The callback may not re-enter this same
object or wait on an operation needing a reserved cell. Successful transactions
may eventually be refused when generation space is exhausted. A snapshot
returns owned scalars; no borrowed non-`Copy` object escapes. There is no deletion,
address reuse, TTL, persistent state, cancellation recovery, or lock-free
progress requirement.

The proof covers object state and callback inputs/returned state effects. It
does not make arbitrary external side effects performed by a callback atomic or
undo them on panic. `panic=abort` terminates the process rather than executing
the rollback destructor; the rollback claim concerns unwinding.

## 2. SC variant: why sequential publication is valid

Let the SC total order of the kernel's atomic operations be S. Split a packed
word into value, generation, and reservation bit. A successful update increases
the generation of every cell in its footprint by one, even if a payload happens
to remain unchanged. No successful update wraps a generation.

### Reservation invariant

A successful CAS changes an unlocked word to that same word with the reservation
bit set. Until the owner publishes or unwinds, another transaction cannot acquire
the cell. The owner records the original word locally. It reserves the complete
footprint before evaluating the callback or publishing any new value. Ascending
reservation order prevents lock cycles between ordinary non-reentrant calls.

This is blocking two-phase locking. A stopped owner can block other threads;
repeated `yield_now` does not make it lock-free or guarantee fairness.

### Transaction linearization point

For a successful nonempty transaction T, choose its **first new-value store** as
the abstract atomic commit point. At that point T still owns every other cell
in its footprint. Treat all abstract values of T as changed at this one point;
the remaining physical stores merely make already-committed values directly
accessible and release their reservations.

An observer cannot return an old value from a not-yet-released cell after this
abstract point in S: such a cell contains a reservation bit. A later writer
cannot acquire that cell until its new generation is installed. Other calls
may acquire cells that T has already released and even finish before T finishes
its final store. They are ordered after T on those dependencies, which is legal
because the calls overlap.

Partial footprints do not invalidate the argument. For example, T can own
`{0,2}`, release 0, and let U acquire `{0,1}` before T releases 2. U observes T's
new value for 0 and is placed after T. A third operation that also needs 2 must
wait or fail snapshot validation until T publishes it. There is no need for all
writers to share a global commit word to explain this execution.

Before T's first store, all its collected input cells are still reserved by T.
No other writer can change them. If an earlier writer abstractly committed
while physically holding one of these cells, T could not have acquired that
cell until the earlier writer installed its new generation. Thus the input
array agrees with the abstract state immediately before T's selected commit
point. Callback execution between final reservation and first store changes
no object state. An empty transaction has no state effects and may be placed
at callback execution.

### Point reads

An SC point read returns only an unlocked packed word. Place its linearization
point at the successful load. A writer that logically committed through another
cell but has not physically released this cell leaves it reserved, so this
point-read rule does not expose an old post-commit value.

### Snapshot reads, including abort/rollback cycles

For each requested key i, let a_i be its first load and b_i the corresponding
validation load. For a successful snapshot, the observed words match and are
unlocked. All a_i precede all b_i in S. Choose a point c between the two full
collections.

No successful transaction can have logically changed i strictly between a_i and
b_i while preserving these observations. If the transaction has released i, its
generation differs. If it has committed through another cell but not released
i, b_i would see the reservation bit. Subsequent successful transactions only
advance the generation, so they cannot restore the old identity.

An aborted transaction **can** temporarily set the reservation bit and restore
the exact old word between a_i and b_i. Therefore the common informal statement
“equal scans prove the physical word never changed” would be false. The actual
argument is that no successful **abstract value/version** change occurred; an
aborted reservation has no abstract effect. At c, every returned logical value
coexists, even if a cell is temporarily reserved by a transaction that has not
committed. This gives one linearization point within the snapshot's call.

The argument works for arbitrary partial overlaps and caller key order; it is
not limited to the disjoint pairs used by the current stress test. It relies on
the common SC order and non-reused successful generations, not on a Loom result.

## 3. Acquire/Release variant: rejected counterexample

Use two cells x and y, initially packed word zero. Let `L = 1<<63` and
`U = (1<<32)|1`. Two independent one-cell transactions perform:

```
Wx: CAS x: 0 -> L (AcqRel); x.store(U, Release)
Wy: CAS y: 0 -> L (AcqRel); y.store(U, Release)
```

Run two readers concurrently, with no synchronization between them until after
their snapshots return:

```
Rxy: snapshot([x,y])
     first loads      x=U, y=0
     validation loads x=U, y=0
     returns [1,0]

Ryx: snapshot([y,x])
     first loads      y=U, x=0
     validation loads y=U, x=0
     returns [1,0]  // in common (x,y) order, this is (0,1)
```

Every load is Acquire. Both snapshots pass all implementation checks. The
modification orders are separately `0 < L < U` for x and y. Each reader can
repeatedly read the same older modification of the other location, satisfying
per-location read coherence. Acquiring x=U establishes an edge from Wx to Rxy;
acquiring y=U establishes one from Wy to Ryx. There is no edge from Wy to Rxy's
y loads or from Wx to Ryx's x loads. The AcqRel CAS in each writer concerns its
own location and does not connect the two independent writers.

The acquire/release rules therefore do not exclude this IRIW execution. In any
serial explanation, however:

`Wx < Rxy < Wy < Ryx < Wx`.

That cycle disproves even serializability of the two returned snapshots, hence
also linearizability. No stalled reader, overflow, panic, ABA, reclaimed memory,
or incomplete writer is needed. A four-thread bounded test must search for this
history; a two-thread pair invariant is incapable of testing it.

Rust documents its ordering correspondence with C++20 and the extra common
order supplied by SeqCst [1]. The normative ordering rules only establish
release/acquire synchronization through the relevant reads-from relationship;
the single total order is an additional SC property [2]. This is a language-
model counterexample, not a prediction that the current x86 machine will exhibit
it. Stronger machine behavior does not prove a portable Rust implementation.

**Required disposition:** remove packed-ar from the set of semantically accepted
comparison results, or keep it explicitly as a rejected research variant.
Retaining it as a “possibly correct candidate” after this counterexample would
misstate the evidence. A repaired weaker-order protocol needs an explicit
cross-reader/global-order argument and new models; inserting an unspecified
fence somewhere is not a proof. The all-SC implementation is the current
accepted reference.

## 4. Callback, rollback, bounds, and generations

### Accepted checks

- Input bounds and duplicates are rejected before acquiring any cell.
- The callback is invoked only after all reservations succeed. CAS retries
  occur before the callback; `FnOnce` prevents an internal retry of user logic.
- A callback unwind runs `Reservation::drop`, restoring every original word.
  New values are local `u32`s and are not installed until after callback return.
- A generation-exhaustion error while reserving a later cell also unwinds the
  local reservation object and restores the earlier reservations.
- In the commit loop, keys/positions derive from a validated array, integer
  generation addition is within range, values are `u32`, and the atomic orders
  are legal. No fallible/user operation remains between first publication and
  setting `held=0`. This matters: a later refactor adding fallible work there
  could make the rollback destructor overwrite already-visible updates.

### Explicit limitations and missing documentation

The packed generation has 31 bits. Each cell permits at most 2,147,483,647
successful transactions from generation zero, then permanently refuses further
transactions involving that cell. At one million updates/second to a hot cell,
that is approximately 35.8 minutes; at ten million, approximately 3.58 minutes.
These are arithmetic illustrations, not measured throughputs. The no-wrap rule
makes the proof sound but prevents a general unbounded-lifetime engine claim.
`LockedCells` and `Store` have no corresponding generation-exhaustion error.
Accepted finite measurements must explicitly remain below this boundary.

Document the callback non-re-entry rule already present on baseline `Store`.
A callback reading its own reserved cell deadlocks. A callback opening another
transaction can also reverse the outer reservation order and produce a lock
cycle. This is a contract restriction shared with lock-based callbacks, not an
argument for removing the guards.

The snapshot API differences should remain visible: atomic snapshots permit
duplicate keys, while `LockedCells::snapshot` calls `order(...).unwrap()` and
panics on duplicates; out-of-range point/snapshot access panics in both paths.
The declared benchmark only uses distinct in-range keys, so this does not spoil
that restricted comparison.

## 5. Benchmark review

### Timing denominator: fix before accepting throughput

Every worker passes the barrier and independently records `start=Instant::now()`
inside `workload`. The reported duration is `max(worker_elapsed)`. A barrier
makes workers runnable together; it does not ensure they are scheduled at the
same instant. If one worker starts 0.5 seconds late and both execute for one
second, the true measured wall interval spans 1.5 seconds, while the denominator
is near one second. Some work also runs after other workers have finished,
changing contention.

Use a shared measurement start/deadline, and include the full measured wall
interval in the throughput denominator. At a minimum, record worker start/end
timestamps and use `max(end)-min(start)`; a common stop window is preferable for
contention comparisons. Record the actual elapsed time and completed operation
counts, including the last completion, instead of assuming the requested
duration. The current 256-operation time-check batch can cause overshoot and
must be included in that accounting.

### Which comparison is actually equivalent?

`AtomicCells` versus `LockedCells` is the useful mechanism comparison for valid
fixed `u32` indices and a bounded number of mutations. Both pad every cell to the
same alignment and reserve all transaction keys before invoking the callback.
Atomic snapshots avoid shared read-lock count updates, while RWLock snapshots
acquire shared guards. Sorting the shared-lock footprint is legitimate work
needed by that implementation in the presence of writers. Keep this competent
shared-reader control; do not make it exclusive merely to increase a ratio.

The `Store` rows answer a different, contextual question. `Store::read` includes
hashing and table lookup; a prepared-read API exists but is not used.
`Store::transaction([a,b], Keep/Keep)` acquires **exclusive shard guards**, hashes
both keys, allocates its lock vector, resolves entries, and observes TTL time.
The native `LockedCells::snapshot` instead acquires **shared per-cell guards**.
Thus a large pair-read ratio against Store does not isolate the cost of atomic
coordination. It includes API, indexing, storage representation, granularity,
and per-call work. These rows must not be averaged with the equal-cell control
or described as a demonstrated new transaction-algorithm speedup.

The `Disjoint` workload assigns distinct logical pairs to workers. It guarantees
distinct physical cell locks only in the fixed-cell kernels. Baseline Store has
256 randomly hashed shards, so distinct pairs may share a shard and collide.
Its random hasher can also change collision patterns between fresh processes.
Label this “disjoint logical keys,” or separately control/report shard routing
when studying synchronization independent of indexing.

### Latency, trace, and scope qualifications

- Sampling one operation in 1,024 yields a sampled latency distribution. Rename
  or document `max_ns` as **maximum sampled latency**. P99.9 from a small sample
  count is a sparse order statistic, not evidence of a stable full-operation
  tail distribution. The data already includes sample_count; use it.
- `Instant` instrumentation has a nonzero floor, especially for a few-load
  kernel. These are timed end-to-end calls, not intrinsic atomic instruction
  latencies. Throughput also includes identical PRNG/assertion/loop work.
- This is closed-loop load; stalled workers issue fewer operations. Do not use
  it to claim fixed-arrival-rate latency or absence of overload queueing.
- Warmup advances each worker's PRNG state until a time deadline. Faster
  backends consume different numbers of random values, so the printed same seed
  does not produce the identical measured trace across backends. Reset the
  measured seed after warmup if identical trace prefixes are intended. The
  current statistical distributions are comparable but not byte-identical
  workloads.
- The end-state sum and pair-equality assertions are useful lost-update and
  fractured-pair checks. They do not cover histories involving overlapping
  footprints such as `{0,1}` and `{1,2}`, nor the IRIW cross-reader counterexample.
- The fixed kernels copy scalars and never reclaim cells. Their results say
  nothing directly about arbitrary borrowed native values, owned removals,
  replacement destructors, dynamic key insertion, TTL, or synchronous durability.
- Padded cell storage is 64 bytes per 4-byte payload in this configuration.
  Equal padding is a fair experimental control, not proof of superior memory
  efficiency for the complete engine.

## 6. Acceptance actions and claim boundary

Before accepting a numerical result:

1. Preserve the AR counterexample and its failed claim as research evidence;
   exclude AR from correct portable contenders.
2. Correct shared-window/elapsed accounting and rerun any prior measurements
   affected by the original denominator.
3. State SC proof premises, finite-generation contract, and callback non-reentry.
4. Add small adversarial histories for partial overlaps, abort/retry while a
   snapshot spans both collections, and the four-thread IRIW pattern. Passing
   bounded models supplements the proof; it does not replace it.
5. Present AtomicCells/RWLock mechanism results separately from current Store
   call-path results, with sampled latency and logical-disjointness labels.

If these gates are satisfied, the strongest supported wording is a measured
benefit or regression for a **restricted fixed-scalar mechanism with SC
publication and validated snapshots**. Ordered two-phase reservation, packed
state words, and double collection are known techniques. No novelty or
complete-engine win follows from combining them in this experiment. The useful
research result may be the measured tradeoff and the portable-memory-model
counterexample, even if no candidate ultimately survives integration.

## Sources

Local source references are the exact file hashes listed above and baseline
`src/store.rs` at the fixed baseline SHA. The theoretical analysis is independent
reasoning over those instructions, not an inference from passing tests.

1. Rust, `std::sync::atomic::Ordering` and atomic memory model:
   <https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html>,
   <https://doc.rust-lang.org/std/sync/atomic/>. Consulted 2026-11-29.
2. C++ working draft, atomics order and consistency (release/acquire
   reads-from rule; SC total-order constraints):
   <https://eel.is/c++draft/atomics.order>. Consulted 2026-11-29.

## Revision check during review

The author applied changes while this report was being written. The reviewer
then inspected these revised files:

| File | Revised SHA256 |
|---|---|
| `kernel/src/lib.rs` | `1049de74b51076517b2e9e967951cf8c2cff10bbd1eb211546e55138f5bfef04` |
| `kernel/src/bin/measure.rs` | `3f13fa5d97a5ebb0f7241813171a067c81a2c0c94c6690125816423ccb495c03` |

The AR implementation is now explicitly labeled rejected, and the measurement
CLI no longer offers it. This satisfies the requested contender exclusion while
preserving a useful negative artifact.

The driver now uses a shared `OnceLock<Instant>`, a readiness barrier, and a
separate start barrier. Workers use the same start/deadline and report elapsed
time from that common start. Thus `max(worker_elapsed)` is now the actual latest
measured completion relative to one origin. The original timing blocker is
resolved for this revision. The 256-operation stop-check granularity is still
included in elapsed accounting. The measured PRNG seed is reset after warmup,
resolving the differing measured-prefix observation.

These revisions permit proceeding with the SC/RWLock measurement comparison.
The finite-generation, no-reentry, sampled-latency, and whole-engine scope
qualifications remain applicable. The callback non-reentry and generic latency
column-name documentation findings were not yet changed in the inspected
revision. No hardware results were reviewed here.

## Final fixed-model audit

Reviewed without executing CPU-intensive work while the hardware matrix ran:

| File | SHA256 |
|---|---|
| `models/src/lib.rs` | `1641997fe671128080a4d94429045c9aff69e589c4241dc43651c8367b127440` |
| `models/README.md` | `ae4e876d237bc500435ee250c130e6ded11d8611638b66ecce8b3d898d0986cb` |

**No additional blocker found.** The 16-event axiomatic IRIW witness matches
the acquire/release counterexample above. The writer's preparatory loads,
reservation CAS operations, final release publications, and both full reader
collections are represented. Modification-order ranks are explicit; successful
CAS reads have the immediate preceding modification as their source.

The witness constructs synchronizes-with edges for noninitial reads by source
event rather than by a general memory-order interpreter. In this fixed table,
the only such sources are events 4 and 7, both release publications read by
acquire loads. Therefore this simplification is correct **for this table**. It
would not be a correct generic rule for an arbitrary event table containing
relaxed writes, but neither the source nor README claims to provide that.

C++20 release-sequence rules add no missing cross-thread edge here. No reader
reads from the intermediate reservation CAS; the two final release stores
already supply the relevant synchronization. There is no later RMW extending
either final publication's release sequence. There are also no SeqCst operations,
fences, consume dependencies, mixed-size accesses, non-atomic concurrent data
accesses, or values manufactured through a reads-from cycle. Consequently no
SC/fence constraint omitted from the fixed checker invalidates this particular
witness. Initialization precedes all worker actions. Adding thread joins after
the returned snapshots does not order the earlier observations between readers.

The README appropriately distinguishes: fixed-witness constraint checking;
capped Loom search; failure of a bounded search to find IRIW; absence of an
architecture execution; and absence of an unbounded implementation proof. It
also describes the kernel/model gaps in retries, callback execution, exhaustion,
and snapshot early exit. The positive modeled-sync test is explicitly confined
to an in-memory event implication and is not called a disk durability proof.

The SC proof was additionally challenged on four edge cases:

- **Repeated read indices:** the common-gap argument applies to each occurrence.
  If two first-collection occurrences contain different successful generations,
  validation cannot return to the earlier generation in S, so that attempt
  cannot succeed. Accepted repetitions therefore agree in logical value.
- **Empty footprint:** an empty snapshot returns the empty state, linearizable
  anywhere in its call. An empty transaction has no state writes and invokes
  its callback once; no first-store linearization point is needed.
- **Rollback ABA:** temporary reservation and exact-word restoration can change
  the physical word without an abstract commit. This is already covered by the
  logical-version argument. A successful intervening update cannot be hidden,
  since its generation is never restored or wrapped.
- **Already-published partial overlap:** after its first publication a writer
  still owns the unreleased remainder. Later operations on released keys are
  ordered after that writer; operations on remaining keys cannot return an old
  post-commit value. No new counterexample arises from that interleaving.

These conclusions remain limited to the reviewed fixed-cell SC specification.
No new code, model execution, or benchmark was performed for this audit.

## Expanded-generation split-cell review

Reviewed `kernel/src/split.rs` at SHA256
`2f6b40405df65f1393466aa1bf5f17fb95222557c750a3efe0b45866e3e1eaa2`.
The source separates a `u32` atomic payload from an atomic stamp containing a
63-bit nonwrapping generation and reservation bit. Both fields use SeqCst for
every access. This review did not modify that implementation or execute tests
or hardware benchmarks.

**Disposition: no correctness blocker found for the declared fixed-scalar
specification.** It is suitable as a separate, semantically qualified control
that measures the cost of expanding generation space. It remains a finite
generation scheme with explicit exhaustion; it does not solve safe generation
reuse or arbitrary-value lifetime management.

### Publication and snapshot proof

The complete sorted footprint is reserved before callback execution. Existing
payloads are read only after each reservation succeeds. Every new payload store
occurs while every stamp in the footprint remains locked. Only after **all**
payloads are installed does the writer begin publishing new unlocked stamps.
Choose the first such stamp publication as the transaction's linearization
point. At that point every physical payload already contains the transaction's
new state, while stamps prevent access to the not-yet-released remainder.
Subsequent physical stamp releases reveal this same abstract commit.

For a successful point read, the payload load is surrounded by two equal,
unlocked stamp observations. A successful writer cannot alter that payload
inside this interval without making the second stamp locked or advancing its
generation. Generations do not wrap. A writer that temporarily locks and
restores the same stamp aborts before any payload store. Therefore the returned
payload equals the logical value at its SC load, which is a valid point-read
linearization point.

For a successful multi-cell read, write a_i and b_i for the first and last stamp
observations of record i. Every payload load occurs after **all** a_i and before
**all** b_i. Equality of unlocked stamps excludes a committed payload mutation
inside each corresponding interval; an uncommitted writer that has stored
payload data still holds the stamp and prevents acceptance. Thus the common
interval from the end of the first stamp collection to the beginning of the
second contains every payload load and has stable logical values for every
requested record. Any point in that interval explains the entire returned
array. This argument specifically needs the all-stamps/all-payloads/all-stamps
structure and the fact that abort never mutates payloads.

Repeated read indices do not invalidate this common-interval argument. Empty
reads return the empty snapshot; an empty transaction invokes its callback
once and has no state effects. Already-published partial overlaps work as in
the packed SC proof: another transaction may acquire a released cell and follow
this commit, but cannot acquire any unreleased cell. The original writer never
touches an already-released payload again.

### Panic, bounds, and progress audit

- Bounds and duplicate transaction indices are checked before reservations.
- Exhaustion is detected before invoking the callback. If a later cell is
  exhausted, the reservation destructor restores previously reserved stamps;
  no payload has changed.
- The callback runs once after all reservations. Its unwind restores the
  stamps; all proposed values remain in local scalar storage until it returns.
- The complete publication array is computed before the first payload store.
  Every array index is derived from a validated array position, and the checked
  old generation is strictly below `MAX_GENERATION`, so `old+1` remains in the
  unlocked range. The commit phase then contains only scalar SC stores,
  fixed-array iteration, and the assignment clearing `held`.
- No user destructor, allocation, callback, checked computation that can fail,
  or fallible I/O is present between the first payload store and clearing
  `held`. This invariant is essential: the destructor restores only stamps,
  so introducing a panic in that interval would expose changed data under old
  generations. Such a refactor would require a new rollback strategy or proof.
- The algorithm is blocking. A stalled callback or partially acquired writer
  can delay other operations; optimistic readers can starve under writes.
  Ascending reservation order prevents ordinary non-reentrant writer cycles,
  and the source now explicitly prohibits callback re-entry/waiting on owned
  cells. No lock-free or wait-free claim is justified.

One nonblocking documentation correction: the header's writer operation list
omits the initial stamp load before the reservation CAS. The uncontended source
path uses that load, one successful CAS, an old-payload load, a payload store,
and a stamp-publication store per cell, plus local bookkeeping. Failed attempts
add further work. The intended comparison with packed cells still correctly
adds a separate old-payload load and payload store and expands read validation.

The production path was reread after integration at SHA256
`53dd9cb6c390e542a1eb9e278dbbbf95fd88d51936e5409839b19f65a8fae9b9`;
the proof-relevant implementation is unchanged and the disposition remains the
same. Integration exposes `SplitCells` from the kernel module.

## Final phase-conclusion audit

Reviewed `RESULTS.md` at SHA256
`24432e787279b3f25261d4580c133312134622855ba6c4d237aa8c9623ba8877`
and `STATUS.md` at SHA256
`030fadb5eabd82e8f66ad03b9f6b7503e9d793da49a24cfa6942fdd7e010d8b3`.
This is a claim/evidence-scope audit. Recalculation of the complete numerical
tables is assigned to another independent reviewer. No additional benchmark
or CPU-intensive process was run.

**Disposition:** the report's substantive conclusions are supported at the
declared fixed-scalar, single-host scope. The stronger single-lock pair controls
are appropriate for the operations actually measured, and their limited
footprint capability is disclosed. They falsify an across-the-board replacement
claim for the two tested SC candidates; the report does not incorrectly average
away their writer regressions. Retaining the read-side hypothesis for a harder
generic-lifetime study is a defensible next step rather than a whole-engine
performance claim.

The memory-model rejection, finite-generation limits, known-algorithm
attribution, sampled-latency restrictions, whole-process CPU measurement, and
absence of storage-memory gains are appropriately bounded. The stopped-reader
ownership discussion correctly requires waiting or an explicit contract change
before moving the same arbitrary value out from under a live borrow. Durable
publication is correctly tied to this baseline's sync-before-visibility
contract, not just eventual durable acknowledgment. Existing process-kill tests
are not offered as proof of a new power-loss-safe durability protocol.

Two concrete corrections are required before the final checkpoint:

1. Narrow the title “read coordination can be removed” to **shared read-side
   writes for fixed scalar cells**. Loads, SC ordering, validation, retries and
   cache traffic remain; the heading must not suggest all read coordination has
   vanished. Likewise, tie the final “universal replacement hypothesis” rejection
   to **these two tested scalar candidates**, rather than to every possible
   future concurrency algorithm.
2. Update the recovery status from checkpoint 3's “run the 120-process matrix”
   next action to the completed two-matrix evidence, final review disposition,
   and exact next phase. The old next action would cause a resumed session to
   repeat completed work and contradict the user-facing phase report.

These are claim precision and continuity corrections, not additional
implementation defects. With them applied, this experiment has an evidence-based
phase stop: the additional control answered the outstanding writer-comparison
question, while further repetitions of the same scalar workload would not
resolve borrowed-value ownership or durable publication. The report explicitly
keeps those research questions open and does not claim that the overarching
original-algorithm objective has been achieved. No new benchmark is required
to address the corrections above.

### Final resolution

Rechecked `RESULTS.md` at SHA256
`dfc08ec2e6ebdcfacc41170760c20ee6dfcaa41ab45a52aaef4879bdaf579de9`
and `STATUS.md` at SHA256
`46a9243e314ef36ef468cace76fdbb4dbfc8ee49a1d5a21f07b2a367da621f20`.
**Both requested corrections are resolved.** The title now explicitly concerns
fixed-scalar reads avoiding shared writes; the final rejection is limited to
the two tested scalar candidates. The recovery status records both completed
matrices and the phase decision, removes the obsolete benchmark action, and
gives concrete ownership/reclamation and durable-publication next steps.

The revised status distinguishes the completed evidence-based phase from the
still-open original-algorithm research program and points resumed sessions to
the correct checkpoints and outstanding issues. This reviewer has no remaining
claim-precision or continuity blocker for publishing the phase checkpoint.
No experiment was rerun and no other file was modified for this resolution.

