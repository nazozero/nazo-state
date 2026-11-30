# Independent source review: persistence regression continuation

This review starts from the fixed #49 delivery
`fea801e0e62a8936300f9520768d37836c7986ab`. It distinguishes source facts,
unresolved mechanisms and the new contiguous-frame candidate. It does not
reclassify the previous adverse runs as noise or claim that source changes
alone establish a performance gain. Compilation, runtime controls and timing
are performed by the coordinating researcher; the prototype author did not
run concurrent builds or performance experiments.

## 1. What the fixed evidence establishes

The preceding candidate combines four-frame vectored submission and lazy
persistence clocks. The full-path matrix has no same-run component ablation.
For single-worker 64-byte writes, P95/P99/P99.9 are worse in all three repeats;
for four-worker 4096-byte writes, throughput is worse in all three repeats.
The sources and retained values support these observations but do not identify
which component, interaction or external event caused them.

Primary references:

- [Fixed report](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/REPORT.zh_CN.md)
- [Fixed journal](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/src/journal.rs)
- [Fixed committer](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/src/commit.rs)
- [Fixed durable API](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/src/durable.rs)
- [Complete-path harness](https://github.com/nazozero/nazo-state/blob/fea801e0e62a8936300f9520768d37836c7986ab/research/persistence-minimum-cost/bench/src/main.rs)

### Single worker narrows the possible mechanism

With one synchronous worker, each call must return before the next is issued.
Each nonempty commit therefore contains exactly one transaction. The change
cannot improve or damage this case through a different number of transactions
per sync group. The four-frame gather loop receives one frame, and the normal
submission changes from header `write` plus payload `write` to one `writev`.
The other measured change removes the wall/monotonic persistence mapping for
non-TTL writes. There is no background writer, deliberate batching wait or
checkpoint inside this measured interval.

The remaining explanations require measurement: time in the write operation,
time in `fdatasync`, time waiting to run, or another full-path cost. Removing
two clock reads does not itself justify assigning a tens-of-microseconds tail
change to the clock. Conversely, a smaller syscall count is not proof of a
smaller tail. The previous `strace` and user-CPU profiles cannot resolve this:
the former perturbs the schedule and the latter excludes blocked and kernel
time and includes setup/recovery.

### Four-worker throughput requires group and progress observations

`Committer::append` enqueues an owned payload under a mutex, assigns the next
ticket, and either becomes leader or waits on a condition variable. The leader
takes all currently pending requests, releases the mutex, writes and syncs,
returns journal ownership and notifies all waiters. It does not drain requests
that arrived during its own sync before returning to the caller. A subsequent
caller becomes the next leader.

Changing submission duration can therefore change when requests reach the
queue and the number of complete transactions covered by a sync. This is a
testable interaction, not an established cause. The fixed-count benchmark also
ends when the last worker finishes, so final low-concurrency progress must be
examined independently of the main distribution. Lower P99 does not imply a
lower mean or a shorter last-worker completion time.

The old four-worker syscall count (542 versus 530 `fdatasync` calls in a
separate traced run) is not evidence of the grouping in the formal 100,000-call
rows. Normal or separately instrumented runs need their own batch histogram,
frame and sync totals, and worker completion times.

## 2. Complete-path work inventory

| Layer | Source fact | Consequence |
|---|---|---|
| Input ownership | The comparison harness calls `value.to_vec()` for each Nazo write; native API takes ownership of `V` | This copy is part of the tested public byte contract. It is unchanged by WAL submission changes and must not be credited to them. |
| Staging | A single write uses a one-element borrowed operation array. A transaction allocates a `Vec<Operation<&K,&V>>` with capacity N. | Avoid claiming every call allocates the transaction operation vector. Removing that transaction allocation is a separate candidate requiring evidence. |
| Encoding | `postcard::to_stdvec` serializes once into a fresh growing `Vec<u8>` before the global committer mutex | Encoding errors precede journal mutation. Avoid a size-count pass that calls arbitrary user `Serialize` twice. |
| Byte codec | Serde's generic `[T]`/`Vec<T>` path uses `collect_seq`. Postcard emits `u8` elements individually; `serialize_bytes` uses a bulk extension. | A `serde_bytes` wrapper changes the caller's native type/codec path. It can be a separate matched codec control, not an unlabelled generic-engine improvement. |
| Queue | `mem::take(&mut pending)` replaces its vector with a zero-capacity vector for each leader batch | Queue backing storage is allocated again. This is real removable work, but a two-buffer pool or queue policy is not justified solely by observing it. |
| CRC | `Journal::append_batch` computes one checksum per payload while the leader owns the sole journal | Necessary checksums occupy the serial submission path despite earlier parallel serialization. Their cost must be measured. |
| Submission | Previous candidate stores each header on the stack and submits header/payload pairs; at most four ready frames per write call | It avoids concatenation but still requires two iovecs per frame. It does not remove an old concatenation copy because the baseline never had one. |
| Synchronization | Every completed group still passes one successful `sync_data` before completion is announced | Fewer submission calls must not be confused with weaker synchronization. |
| Publication | The enclosing store holds affected shard write guards through commit; mutation is installed only after success | Moving frame preparation earlier within that guarded operation does not permit pre-sync visibility. |
| Destruction | The leader's batch is dropped after `finish` has restored ownership and notified waiters, but before the enclosing store call returns | Allocated payloads and queue storage are freed while the leader's outer shard guards may still be held. This is unchanged by the frame candidate. |
| Recovery | Journal validates each full frame, then typed recovery decodes the entire operation vector and checks trailing bytes | Faster user-CPU decoding is a separate optimization; skipping overwritten historical validation would change integrity semantics. |
| Checkpoint | Explicit full-shard exclusion, snapshot serialization, temporary-file sync, rename, directory sync | The new append-only representation does not alter this path or overlap #51's checkpoint-lock research. |

The dependency details above were read from the installed fixed
`postcard-1.2.0` and `serde_core-1.0.229` sources used by the repository lockfiles:
`postcard/src/ser/mod.rs::to_allocvec`, `ser/flavors.rs::AllocVec`,
`ser/serializer.rs::serialize_bytes/serialize_seq` and
`serde_core/src/ser/impls.rs` sequence implementations. They are source facts,
not percentages of measured write cost.

## 3. Candidate: prepare one contiguous frame before entering the queue

The prototype changes only `src/journal.rs`, `src/commit.rs` and
`src/durable.rs`, plus correctness controls. It retains the preceding lazy
clock change while changing the physical representation of the queue entry:

1. Create the existing Postcard `AllocVec` storage and append 20 zero header
   bytes before encoding.
2. Invoke user `Serialize` exactly once, appending the same payload encoding
   to that buffer.
3. Compute the existing length, inverted length and CRC over payload bytes
   only, then overwrite the 20-byte reserved header.
4. Enqueue a `PreparedFrame` whose byte vector is private.
5. Submit one ready contiguous frame using ordinary `write_all`; submit more
   than one using one iovec per frame, still in chunks of at most four frames.
6. Keep the existing single sync for the entire taken queue, ticket completion,
   notification and publication protocol.

This does not concatenate an already-created payload with a new frame vector:
the payload is encoded directly after the reserved prefix. It does not remove
Serde's per-byte work, the payload's ownership allocation, the necessary CRC
scan, or ordinary vector growth copies. It removes the separate physical
header/payload submission and moves the existing checksum work before the
single-journal interval. No extra queue, background task, waiting window,
size threshold or adaptive policy is added.

### The allocation change is part of the candidate

Starting a growing vector with a 20-byte prefix can change capacity growth and
allocator size classes. For example, geometric growth starting from 20 differs
from growth starting at an empty vector's first small allocation. Small values
can retain more spare capacity while some 4 KiB records can retain less. The
actual compiler, allocator and encoded length determine the final sizes.
Therefore a measured gain cannot all be attributed to write versus writev or
parallel CRC. Allocation counts/requested bytes, or a separately controlled
variant, are needed before making that attribution. The candidate deliberately
does not add a guessed value-size reservation policy.

### Correctness argument

- `PreparedFrame` has a private byte vector. Production callers obtain it only
  through the complete encoder; the journal cannot accidentally accept a raw
  payload as a frame. A raw constructor exists only under `cfg(test)` for
  existing unit controls.
- Reserved bytes are not part of the Postcard payload or its CRC. The emitted
  file remains `NZSTATE1`, followed by the same little-endian length, inverted
  length, CRC32 and payload for each transaction. Each frame retains its own
  boundary even when several are in one write call.
- Serialization/CRC happens before ticket assignment and journal mutation.
  A serializer error or panic does not create an enqueued partial frame. There
  is no second invocation of user serialization.
- Moving preparation before queue admission may reorder independent pending
  calls; this does not violate real-time order for completed calls, and
  conflicting shard operations remain serialized by their existing guards.
- `write_all` preserves short-write/EINTR/zero-progress/error handling for one
  contiguous frame. Existing `write_slices` handles multi-frame short writes.
  Neither path acknowledges until the common `sync_data` succeeds.
- Journal poison is still set before any append I/O, cleared only after a
  successful sync. Leadership failure/unwind still marks the committer failed,
  restores ownership and wakes followers. Completion advances only on success.
- Recovery and checkpoint bytes/parsers are unchanged. An interrupted append
  may leave a prefix of complete unacknowledged transactions plus an incomplete
  final frame. It must never recover only part of a single transaction.
- The candidate does not strengthen or weaken the existing concurrent health
  check windows. Claims about fail-stop behavior must retain that existing
  API/overlap scope instead of promising a newly global instantaneous barrier.

No source-level correctness blocker was found in these changes. This statement
does not replace executable failure controls or full-path timing.

## 4. Required observations and controls

Use the same binary for baseline, lazy-clock-only, previous write method and
combined old candidate where possible, with the same payload/schema, exact
state checks and fixed operation counts. Separate syscall/phase diagnostics
from normal throughput and tail measurements. Preserve all repetitions,
including adverse rows; inspect normal full-path values before interpreting
profile proportions.

The highest-value discriminators are:

| Question | Observation that can distinguish it |
|---|---|
| Does the single-worker regression occur before or inside sync? | Per-call phase samples including encode, submission, `fdatasync`, and full call, with actual wall and thread-CPU scope |
| Does faster preparation reduce effective grouping? | Batch-size distribution, frames committed, successful sync count and their exact identity `sum(batch sizes) == committed frames` |
| Is four-worker elapsed time a completion-imbalance effect? | Every worker's start/finish, mean service time, and counts while workers are still active |
| Is the vector path itself expensive? | Matched single-worker ordinary-write versus vectored-write control; syscall durations outside acceptance timing |
| Did CRC move remove serial work? | Frame preparation CPU and leader write-phase CPU with equivalent byte counts; do not infer solely from a profile percentage |
| Did allocation change? | Allocation/reallocation calls and requested bytes in a separate diagnostic executable |
| Is host interference sufficient to explain a slow block? | Available per-thread scheduling/resource counters and filesystem context; preserve an unresolved residual when event visibility is insufficient |

The prefix controls in `../faults` adapt the old Linux fault suite without
modifying its frozen historical source. They use actual `write` interception
for the new single-frame path and retain `writev` interception for checkpoint
and multi-frame submission. The fifth-frame transition from `writev` to `write`
has its own failure case. Constructors in those tests use real production
serialization of fixed arrays and unit values; they do not alter production
visibility or compile in raw constructors.

Two new unit controls check byte-for-byte compatibility with the legacy
payload encoder over empty/small/varint-boundary/large values and confirm that
user serialization is invoked exactly once before journal submission. Existing
concurrency, torn-tail, corruption, lock-ownership and recovery tests remain
relevant. No test here claims physical power-loss coverage.

## 5. Adoption boundary

The previous negative result remains valid evidence and the new representation
is a candidate until the complete workload matrix passes the user's joint
throughput/CPU/tail objective. A locality or syscall improvement is not enough
to promote it. If it reproduces a material small-value or large-value regression,
retain the baseline and deliver the measurements instead of adding a switching
strategy to conceal it.

This research does not alter TTL policy, checkpoint locking, native memory
structures or F/P/Q's destruction changes. F should receive only the final
reviewed hunks and their exact source/experiment identities.
