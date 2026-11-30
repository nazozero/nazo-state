# Final semantic and diagnostic-boundary review

Reviewed frozen source: `835a35653b9030727714eb058f1da8a579257e26`.
Parent source: `fea801e0e62a8936300f9520768d37836c7986ab`.
Review scope: production source, generated diagnostic transformations, the
stored 23-case local syscall report and ten local diagnostic observations.
No build, fault experiment or performance measurement was started by this
reviewer. The formal full-path/ablation campaign was still running when this
review was written; this document makes no formal performance claim.

**Verdict:** no new atomicity, publication, failure or recovery defect was found
in the frozen prefix-frame implementation. The local stored fault evidence is
consistent with those sources. The 12,000 joint diagnostic rows satisfy the
checked count and phase invariants. The diagnostics locate wall time within
source regions but do not classify all that time into CPU, storage blocking
and runnable scheduling delay. They cannot establish the root cause of the
previous host's two regressions on their own.

## 1. Source identity

The local fault report was originally produced while the new production files
were uncommitted over the parent revision. Its recorded source hashes, rather
than its parent HEAD alone, identify what was executed. All 13 recorded source
and harness inputs match the reviewed working tree. All 33 recorded inputs in
the local diagnostic manifest also match. The ten archived gzip files match
their individual index hashes; manifest, index and COMPLETE identities agree.

| Reviewed production file | SHA-256 |
|---|---|
| `src/journal.rs` | `2fcb2240b0d9350938bb1ef9460d9d6214e9547158b8368883bd5adfdb0316b9` |
| `src/commit.rs` | `28858f7bc637cfcec894a38ac54fdecc7d6c0a2df76400ba9b07563180ce7734` |
| `src/durable.rs` | `e9f1272577bf51632b3d83c2b4901210d8afca4a3082fcd6971b81e682b92a9c` |
| Unchanged `src/store.rs` | `802e96bfd78dec73ecac30f5ab4984721fe6d3fad225a05a4766ab3f65a3dfd4` |

The machine-readable count review and evidence hashes are in
[`local-diagnostic-invariants.json`](local-diagnostic-invariants.json).
The original fault report is
[`../evidence/local-faults.json`](../evidence/local-faults.json).

## 2. PreparedFrame and error paths

`PreparedFrame::encode` allocates the existing Postcard `AllocVec`, inserts 20
placeholder bytes, invokes `Serialize` once, computes the existing header over
the completed payload, and overwrites only the reserved prefix. The frame's
inner vector is private. The production committer accepts this type rather than
an arbitrary vector; its raw constructor exists only under `cfg(test)`.

The framing proof is direct:

- The header length is the completed vector length minus 20, so the prefix is
  excluded from both the payload length and CRC.
- The unchanged `frame_header` writes length, bitwise-inverted length and CRC
  in the same little-endian representation.
- The payload encoder and schema are unchanged. `AllocVec` is the same Postcard
  storage flavor used by the old `to_stdvec`; its initial occupancy is the
  only storage-layout difference.
- Each queued object remains one complete transaction frame. Combining
  frames in an I/O call does not combine their transaction/recovery units.

If serialization returns an error after writing some bytes, only the private
temporary vector is affected. `?` returns before constructing a frame and
before calling `Committer::append`. There is no ticket, WAL append, poison
transition or memory publication for that failed encoding. The enclosing
store's existing before-publish callback propagates the error without applying
the staged change. A serialization panic likewise unwinds before journal
admission; existing restrictions on user destructors, aliases and callback
re-entry still apply. The candidate does not introduce a second invocation of
user serialization or an encoded-size prepass.

The executable controls include byte-level compatibility and a successful
serializer invocation-count check. They do not contain a dedicated public-API
serializer which writes a prefix and then deliberately returns an error or
panics. Source review supports those paths, but they should not be described
as separately fault-injected. If a further focused correctness check is desired,
one such serializer case can verify unchanged WAL bytes, unchanged visible
state, a healthy subsequent write and recovery; it requires no production
mechanism or performance rerun.

## 3. Submission, completion and recovery

### Single-frame and multiple-frame paths

`Journal::append_frames` checks health, sets poison, then collects up to four
complete frame slices. For a one-frame chunk, `write_all` writes the contiguous
header plus payload and retains the standard short-write, EINTR, zero-progress
and error behavior. For a larger chunk, the existing `write_slices` advances
only the bytes actually written; short writes may leave one remaining iovec,
which it continues to submit correctly through `write_vectored`.

An empty payload still has a nonempty 20-byte frame. No zero-length transaction
frame is lost by the single-frame shortcut. The five-frame case uses one
four-frame vector call followed by an ordinary single-frame write; failure in
that final write is covered independently in the new suite. A complete first
chunk may recover after the failed later chunk because those transactions were
unacknowledged, while a partially written frame may not partially recover.

One common `sync_data` remains after all chunks. Poison is cleared only after
success. An error in any chunk or in synchronization leaves the journal
poisoned, and `Leadership::finish` retains fail-stop behavior, discards queued
requests, restores the journal ownership slot and wakes waiters. The completed
ticket watermark advances only on success. The existing leadership unwind
guard remains in place.

### CRC placement and ordering

The checksum is calculated **after serialization, in the same preparation
call**, before queue admission. It is not fused into serialization: it still
scans the payload once. The old checksum ran while one caller owned the journal,
outside the queue mutex but inside the globally serial journal-ownership
interval. The new checksum can execute concurrently for independent guarded
operations. This deletes work from that serial interval rather than deleting
the checksum itself.

Preparation can change which concurrently active, nonconflicting request
obtains a ticket first. That does not violate completed-before-invoked ordering:
each invocation finishes preparation and sync before returning. Conflicting
keys/shards retain their previous guarded order. The enclosing `mutate` and
`transact` paths still hold affected shard write guards through the commit
callback and install memory changes only after that callback succeeds.

### Unchanged guarantees and limits

Recovery continues to validate complete headers and payload CRCs, decode the
entire typed operation vector, reject trailing bytes, and discard only an
incomplete final frame. Snapshot encoding and its file-sync/rename/directory-
sync sequence are unchanged. The same directory-lock inode remains owned.

The candidate does not modify the existing health-check overlap windows or
promise that an I/O error proves the transaction absent after recovery. It
does not weaken failure behavior to match an external engine. The 23 stored
local cases all passed and record actual injected events; they cover real
process/filesystem faults, not physical power loss or honest device-cache
behavior. Existing process-kill and concurrency controls remain relevant.

## 4. Cost changes that must be attributed honestly

The new representation removes the separate physical header/payload submission
for ordinary append. A single ready frame uses one ordinary write rather than
two writes in the original baseline or a two-iovec write in the previous
candidate. A group still uses bounded vector submission, now with one iovec
per frame. It moves the necessary CRC out of the journal ownership interval.

It does **not** remove input `to_vec()` ownership copying in the byte harness,
Serde's generic per-byte `Vec<u8>` encoding, the queue's backing-vector churn,
native value destruction, or payload reallocation as the encoding vector grows.
The baseline had no payload-concatenation copy to eliminate. The 20-byte prefix
changes capacity growth and payload alignment, so allocation or cache effects
may contribute to any measured result. This review found no allocation census
that quantifies them, and no individual CPU span for the checksum.

The serialization work, checksum and submission work remain coupled within the
new candidate. A gain in one scene cannot establish that each component is
independently faster. Conversely, a failing scene should be retained without
adding a value-size or load-switching policy merely to remove the adverse row.

## 5. Diagnostic instrumentation review

All internal timers and TLS calls are gated by the research `diagnostic`
feature, including the module export. Source transformation is restricted to
generated benchmark packages; the normal production source has no timers.
The normal generated build removes those call sites. Added scopes around
encoding, condvar waits and sync do not add an owned resource or alter error
propagation when the feature is absent.

Each worker clears its own counters before the ready/start barriers. It fixes
the complete service duration before taking the counters, and the sample
vector's capacity is reserved before the phase. Per-row sample copying and
counter extraction are excluded from that row's service timestamp, but they
still change the interval before the next call. Internal timestamp and TLS
costs remain inside the measured call. Thus instrumentation changes costs,
scheduling and batching even though it uses no shared counter.

### What the columns mean

| Field | Included work and limits |
|---|---|
| `precommit_ns` | Health checks, key hashing/lookup, shard acquisition and user callback until the before-publish closure. It is not a pure shard-lock-wait timer. |
| `serialize_ns` | Old variants: Postcard encoding. New candidate: prefix preparation, Postcard encoding, CRC and header fill. The name alone must not imply equal subwork. |
| `queue_lock_ns` | Initial committer mutex acquisition. It excludes lock reacquisition within condvar wait and the lock taken by leader finish. |
| `frame_prepare_write_ns` | Journal entry through completion of all writes, before sync. Old variants include CRC; candidate does not. It includes loop/header work and any time descheduled in that region, not only syscall time. |
| `sync_ns` | Wall duration of a leader's `File::sync_data` call. It is not device latency alone and is zero for followers whose durability was provided by another leader. |
| `leader_finish_ns` | Completion mutex acquisition, state updates and notification. It is not a direct count or duration of kernel wakeups. |
| `condvar_wait_ns` | The whole condition-variable wait and mutex reacquisition, potentially repeated. It combines sleeping, runnable delay and lock contention. A waiter can later become leader. |
| `committer_total_ns` | Inclusive committer call, including the preceding committer fields and batch destruction. It must not be added to its children. |
| `durable_change_or_tx_total_ns` | Inclusive internal durable method; outside-wrapper input allocation and returned-value destruction can still appear only in complete service time. |

There are gaps between the named leaf phases. For example, clock mapping and
operation-vector construction occur after the precommit timer is stopped but
before the serialization timer begins. Those residuals must not automatically
be labelled scheduling, shard waiting or unexplained I/O.

For complete-phase work placement, aggregate `serialize_ns` plus
`frame_prepare_write_ns` can compare boundaries with that qualification. For a
single call, however, a leader's write/CRC span includes other callers' frames.
The corresponding follower spans are zero. Per-call sums are therefore not
an equal per-transaction CPU cost. No phase currently measures thread CPU.

The comment saying CRC is computed "while serializing" should be read only as
membership in the `serialize_ns` span. It must not become a report claim that
serialization and CRC traversal were fused.

## 6. Stored local observations: invariants only

All ten observations used the fixed-hash diagnostic build and identical
recorded key-to-shard mappings. Each contains exactly 1,200 successful service
samples, with complete payload/cardinality/recovery checks. The counts below
are logical instrumented groups and waits, not direct syscall or scheduler
event counts.

| Scenario | Variant | Samples | Leaders / logical sync groups | Led frames | Condvar wait calls | Wait then lead |
|---|---|---:|---:|---:|---:|---:|
| 4 workers, 4096 B | baseline | 1,200 | 542 | 1,200 | 1,325 | 9 |
| 4 workers, 4096 B | lazy | 1,200 | 539 | 1,200 | 1,331 | 10 |
| 4 workers, 4096 B | writev | 1,200 | 588 | 1,200 | 1,650 | 426 |
| 4 workers, 4096 B | prior | 1,200 | 549 | 1,200 | 1,371 | 69 |
| 4 workers, 4096 B | candidate | 1,200 | 543 | 1,200 | 1,330 | 16 |
| 1 worker, 64 B | each of all five | 1,200 each | 1,200 each | 1,200 each | 0 each | 0 each |

The local grouping differs even with the same topology. This proves that group
size and leader role are runtime observations; it does not prove that the old
formal throughput regression was caused by grouping. The unusually frequent
wait-then-lead calls in the local writev row are retained, with no fairness or
scheduler explanation invented from their count.

The independent checks cover all 12,000 joint rows:

- Field order/shape, nonnegative integer values, HDR sample totals, per-worker
  row counts, planned cases, archives and source identities.
- Complete service contains durable total, which contains the disjoint
  precommit, encoding and committer intervals.
- Committer total contains the initial queue acquisition, journal write span,
  own sync, leader finish and own condvar-wait intervals.
- Each call leads at most once. A leader owns between one and the worker count
  of frames; follower calls have no local write/sync/finish interval.
- Sum of led frames equals 1,200 in every phase. Wait duration/count presence
  agrees. All single-worker calls lead exactly one frame and never wait.
- WAL growth is identical across variants: 124,800 bytes for the 64-byte
  phase and 4,964,400 bytes for the 4096-byte phase.

No checked invariant failed. These 1,200-call observations are too short, too
intrusive and on a different execution host to decide formal P99.9 adoption.

## 7. Remaining attribution gaps and the smallest useful checks

`sync_ns` and condvar durations are wall spans. Current evidence does not
separate on-CPU work, blocked storage time, runnable scheduling delay, guest
steal or host/device contention within those spans. A large sync span is not
by itself proof of a slow device. A large condvar span is not by itself proof
of a bad mutex. `service - CPU` is not a valid measurement of disk wait, and
`committer_total - known children` is not a valid scheduler classifier.

No new production queue, scheduler or background writer is needed to resolve
the next question. The smallest additional checks, if the formal evidence
still leaves a material regression, are:

1. Add thread-CPU snapshots around the relevant existing diagnostic region,
   with per-worker scheduling/context-switch counters before and after the
   phase. This can separate on-CPU growth from off-CPU growth while retaining
   an unresolved off-CPU category; it cannot alone divide sleeping from
   runnable delay at every event.
2. In a separate short diagnostic, correlate the specific WAL FD's write and
   sync durations with available scheduler switch/wakeup events. If permitted
   event access is unavailable, report that boundary rather than change kernel
   policy or call the entire gap I/O.
3. For the old 4 KiB hypothesis, compare complete batch histograms, logical
   sync groups and worker completion imbalance at matched topology before
   changing the committer. Those counts already exist in the instrumented
   implementation; no extra batching policy is required.
4. If a residual appears in frame preparation or CPU rather than sync/wait,
   use one separate allocation/requested-byte census or a checksum-specific
   CPU span. This distinguishes changed vector growth from syscall/CRC
   placement without introducing a buffer pool on speculation.

Only the concrete unresolved branch should trigger a follow-up check. The
current review supports keeping the minimal candidate available for complete
measurement; it does not justify replacing the existing group-commit protocol
or declaring either historical regression solved.
