# Independent TTL cost and contract audit

> Historical source/contract review from the F7/C1 development stage. The adopted C3 unit and its exact source hashes are in [ADOPTION_REVIEW.md](ADOPTION_REVIEW.md). Later timing-coordination limits are in [COORDINATION.md](COORDINATION.md).

This is a source review of inherited F checkpoint
`ac8f72426d1563c524b933df5c50b9980f461033`, performed independently of the
TTL implementation author. It does not report execution or performance results.
The reviewer read `src/store.rs`, `src/durable.rs`, `docs/semantics.md`, current
state/persistence tests, and the round-seven expiry and code-generation reviews.

## Required contract

- Exact exclusive monotonic deadlines: a record is absent at or after its deadline.
- The observation time follows the relevant lock admission. Transactions have one
  observation instant after their complete declared key set is protected.
- Native values are borrowed only under protection; cleanup cannot invalidate a
  granted borrow. Retired owners are synchronously dropped after unlocking.
- Sweep is physical maintenance, not an atomic whole-store snapshot. Changes
  overlapping one shard's observation may be reclaimed by a later sweep.
- Durable mutations retain serialization, complete journal append and sync before
  publication. A successful TTL-only optimization cannot alter these guarantees.

Source: [semantic contract at the inherited commit](https://github.com/nazozero/nazo-state/blob/ac8f72426d1563c524b933df5c50b9980f461033/docs/semantics.md).

## Actual work and candidate deletions

| Path | Inherited work | Review decision |
| --- | --- | --- |
| Ordinary/prepared read, hit without TTL | No clock or expiry-summary access | Preserve. There is no extra TTL clock here to remove. |
| Read miss | No record and no clock | Preserve. |
| `mutate`/update/insert | One `Record::live` call for an existing record; it reads a clock only for `Some(deadline)` | No repeated liveness calculation exists in this inherited source. Do not claim its deletion. |
| Remove | One conditional liveness check under the write lock; destruction after unlock | Preserve the post-admission time and owned-return behavior. |
| Transaction | Unconditional `Instant::now` even when N=0, every key is absent, or every resident has no TTL | A local lazy observation can remove this clock without a pre-scan or shared state. |
| `sweep(0)` | Cursor fetch-add(0), clock, origin conversion, then zero iterations | Return default stats before those operations. No state or progress changes are required. |
| Full sweep | Cursor fetch-add by the number of shards | A relaxed load can preserve the same start modulo shard count; see proof below. |
| All-sentinel sweep | One clock and origin conversion although every gate is `NO_EXPIRY` | Reading each gate and skipping the sentinel before lazily acquiring a common time removes that clock. Finite-TTL branches still need full measurement. |
| Durable no-TTL put/delete | Wall and monotonic clocks are both read before encoding, although neither timestamp affects the encoded operation | A lazy shared clock pair inside the finite-TTL encoding arm is semantically possible. Keep this separately reviewable from storage changes. |
| Constructor/open/checkpoint | Clock work is infrequent or covers many records/recovery | Do not add lazy shared initialization, a registry or another state machine solely to remove these reads. |

No source-only finding establishes zero regression: changed layout, generated
code, branching and inlining still need the parent's complete-path experiment.

## Lazy transaction observation: proof and smallest shape

The current transaction acquires every relevant shard in global order and then
locates all declared records. Their keys, values and deadlines cannot be changed
through the store API while those guards remain held.

Let `t` be the instant sampled on the first finite deadline examined while
constructing the callback's entry array. All finite deadlines use this same `t`.
An absent record remains absent; a record with no deadline is live independently
of `t`. Therefore every returned entry is exactly the declared set's protected
state at `t`. If no finite deadline exists, every instant during the protected
interval gives the same expiration result and no clock value is needed.

An extra scan for `Some(deadline)` is unnecessary. The private `Record::at` has
one production caller. It can accept `&mut Option<Instant>` and use
`*now.get_or_insert_with(Instant::now)` only inside the finite-deadline predicate;
the transaction initializes `now = None` and passes it to every `at` call.
No public clock abstraction, new store field, atomic counter or table traversal
is required.

The actual sample moves from before bucket resolution to the first finite
comparison after resolution. The documented contract requires a single instant
after full lock admission, not an exact source-program point before lookup.
An entry that expires during lookup can consequently be absent in the new
execution while live in the old one; both use a valid protected observation
instant. This difference must be stated rather than claiming identical wall-time
decisions for every arbitrarily delayed lookup.

**Rejected shortcut:** independently invoke `Record::live` on each transaction
record. Two records with the same deadline can be examined on opposite sides of
that deadline and appear live/absent together, although no single instant has
that state. A shared lazy instant prevents this fractured TTL observation.

Useful targeted validation includes all-absent/all-permanent transactions,
mixed permanent/past/future entries, N=0, lock contention crossing a deadline,
and the private helper retaining its first sample across a deliberate deadline
crossing. Existing structural transaction/model/panic/durable tests remain the
integration gate. Repeated benchmark timing does not replace these checks.

## Sweep changes and concurrency

### Zero budget

The returned stats are always zero. `fetch_add(0)` changes no cursor value and
the sampled time is not used. Early return removes only work with no contract
effect. `DurableStore::sweep(0)` must still perform its existing health check.

### Full-budget cursor

Let S be the shard count. S is a power of two and divides the machine integer
modulus. Every used position is `(cursor + offset) & (S - 1)`. Adding S to the
cursor leaves every future position unchanged modulo S, even on integer wrap.
Replacing a full-budget `fetch_add(S, Relaxed)` by `load(Relaxed)` therefore
preserves the start index seen at that atomic observation and all future modulo
positions. Partial sweeps still require fetch-add to assign their advancing
windows. An unconditional start=0 would change traversal order; retaining the
load is the narrower change.

### Lazy sweep time

The finite encoding is bounded by `u64::MAX - 1`; the sentinel is `u64::MAX`.
Thus a sentinel always means no due record in the associated observed published
state and may skip the clock. On the first finite gate, sample one `(now, tick)`
pair and reuse it for all finite gate comparisons and exact deadline checks.
Keep the write-lock recheck and summary repair exactly as inherited.

If a writer lowers a previously observed sentinel after the sweeper skips it,
that write overlaps that shard observation and can be collected later under the
existing contract. The optimization does not authorize an unlocked table read,
early destruction or a stronger global-snapshot claim. The no-TTL sweep saves a
clock; a future-deadline sweep may pay an extra sentinel/lazy branch, so it is a
separate candidate with an adverse-case measurement obligation.

## Summary repair and renewal costs

The inherited invariant is a conservative local lower bound on every resident
finite deadline. Lowering, exact scanning and raising all happen under the
same existing shard write lock. This excludes the #12 stale=3, writer=5,
cleaner=100 interleaving. Merely strengthening an atomic ordering would not
exclude that interleaving for a global value-only upward repair.

Cancellation, deadline extension, deletion and no-TTL replacement can leave a
low summary. This is safe but can create a future full-shard scan. Repeatedly
shortening then extending one key can repeatedly recreate that debt. Adding an
exact heap/wheel may remove scans but introduces update, identity and memory
work; an experiment must charge both, including cancellation and concentrated
expiry. No global TTL count, global minimum or hierarchy is justified merely to
improve empty sweeps.

The inherited public API has only Keep/Put/Delete. A native non-Clone value
cannot be renewed or have TTL cancelled without constructing a replacement
through that API. A metadata-only renewal API is a concrete separate opportunity
from #11. Its gain must be attributed to avoiding payload replacement, not to a
new expiration index. If added, it must reject logically expired residents,
serialize with cleanup, lower the gate on shortening, preserve pointer/owner
identity, and define transaction/durable behavior explicitly. A durable delta
cannot discard the old Put during replay just because its old deadline has
passed before a later successful renewal is processed.

## Durable clock-pair deletion

`encode_operation` ignores both clocks for Keep, Delete and Put with no TTL.
Its finite-TTL arm uses one wall/monotonic pair to decide whether to write Delete
and to translate the monotonic deadline into an absolute UTC deadline. A local
`Option<(SystemTime, Instant)>`, initialized once per durable operation or
transaction and evaluated only on first finite Put, can remove no-TTL clock
reads while keeping one common pair across a transaction.

The existing acquisition order is wall then monotonic and should remain so;
this review does not redefine the absolute-clock approximation. Keep the expiry
comparison and conversion together. Preserve expired overwrite as a Delete so
reopening cannot expose an older value. No-sync acknowledgments, delayed logging
or skipping journal health checks are outside this optimization.

The current fixed source's reopen tests, failed checkpoint health tests and
crash tests are relevant but do not certify a new TTL-delta log format. If only
clock acquisition changes, the existing Put/Delete format and sync sequence
can remain unchanged.

## Proposed single-key metadata-only expiration setter

The parent proposes `set_expiration<Q>(&self, &Q, Option<Instant>) -> bool` for
the native store and a durable counterpart that encodes the existing complete
Put/Delete format while borrowing the protected current K/V. This is narrower
than extending every `Change` and transaction operation with a TTL delta.

The intended boolean means that a live current record was observed under the
write lock and the new deadline was applied. It does not promise that the new
deadline remains live at method return.

| Situation | Required result/state |
| --- | --- |
| Missing key | False, no record is created. |
| Physically resident but already expired | False, no revival, including cancellation or a future new deadline. |
| Live record, future deadline | True, same native K/V identity, new deadline exact. |
| Live record, None | True, cancellation; an older low gate may remain until sweep. |
| Live record, elapsed deadline or zero remaining duration | True, same resident now logically absent; subsequent setters return false. |
| Borrower holds protection while old deadline passes | Setter waits, then observes absence after its own lock admission. |
| Another Put replaces the old incarnation | Setter acts on the current exact key found under lock, without an old queued timer/coordinate. |
| Encoding/commit failure | New deadline and gate remain unpublished; preserve existing durable failure policy. |

The volatile path may hash and look up once, validate liveness once, lower the
summary if needed, and assign the deadline. It must not replace, clone, serialize,
drop or separately allocate V. Existing guard protection suffices for native
lifetime. No timer identity or generation is required because no stale timer
record is introduced.

For durability, observing the old record live and then crossing its old deadline
while syncing does not invalidate the admitted renewal/cancellation: all
conflicting observations are blocked, and this is the existing update behavior.
Conversely, if the **new** deadline passes while syncing, the published memory
record must retain that same now-elapsed deadline. Persisted absolute time must
not be recalculated by adding the originally requested remaining duration to
the end of sync; that would silently extend the TTL. Logging a complete borrowed
Put captures the value even if an earlier Put's old deadline is already expired
when recovery processes history. An elapsed new deadline may use the existing
Delete encoding, preserving the no-old-value-revival rule.

This review recommends checking pointer/payload identity, exact Drop counts,
shorten/extend/cancel, elapsed-deadline non-revival, replaced incarnations and
concurrent sweep. The independent `tests/ttl_minimum_cost.rs` added by this
reviewer targets those native cases. All five tests subsequently passed with
`cargo +1.100.0 test --offline --locked --test ttl_minimum_cost` (0.22 seconds,
debug profile). Durable tests should separately cover
reopen after extension of an old deadline that expires before replay, durable
cancellation, immediate expiry and false-path WAL stability. Those tests must
use the real complete Put/Delete log, not a mock delta.

## C1 implementation diff review

After the cost audit and test draft, the reviewer read the parent's first
implementation diff. Reviewed working-tree identities were:

| File | SHA-256 |
| --- | --- |
| `src/store.rs` | `904a3bc1e98c6d9103af3ba0db15ada829f303e509dc4c4e5b7dbef40a464b61` |
| `src/durable.rs` | `9dd8eb91a2ff6dbd866a5a4ba61ce16dc73333606c6b62bfc296a6856e10f63a` |
| Independent `tests/ttl_minimum_cost.rs` | `a40c23fd14251e60cfeeebca596432f770e416f6b7e0de141c1d93c77b575740` |

**No correctness blocker found in this C1 implementation under the stated
contract.** The implemented lazy `Record::at` shares one observation; sweep
retains sentinel discrimination, the original Acquire gate read, under-lock
recheck and Release repair. Empty/full cursor handling matches the proofs above.

`change_expiration` hashes once, holds the matching shard write lock, performs
exact-key lookup and rejects non-live state before invoking its hook. It borrows
the stored K/V into the hook, then lowers the gate and assigns the deadline only
after success. The durable setter invokes that hook using the existing complete
Put/Delete encoder and append/sync path. Health checks remain before and after
the operation. No old-incarnation delta, new owner, collection, serialization in
volatile mode, or premature deadline publication was introduced.

The new `encode_put` retains elapsed-deadline Delete encoding and shares the
lazy clock pair for every finite Put in a transaction. It does not recalculate
remaining TTL after sync. Checkpoint and recovery formats are unchanged.

This reviewer authored and ran the independent native test file but not the
production implementation or its benchmark. The reviewer has not counted
dynamic clock calls or measured performance. Parent validation and source-frozen
results are separate evidence. Later source changes require another identity
check or scoped re-review. The round-seven ordinary-read regression and
shared-guest hardware limitations remain binding evidence.

## Complete-path harness review before measurements

Reviewed the inherited and new native, byte, payload and lifecycle paths in
`bench/src/main.rs`, plus the initial `bench/runner.py`. No performance run was
started by this reviewer.

### Source lineage

Byte-for-byte checks established that `f7_store.rs` is exactly
`ac8f72426d1563c524b933df5c50b9980f461033:src/store.rs`, SHA-256
`6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9`.
The Baseline snapshot is exactly `306d40af3cbf2fa591ddc7735064078ce2000903:src/store.rs`,
SHA-256 `802e96bfd78dec73ecac30f5ab4984721fe6d3fad225a05a4766ab3f65a3dfd4`.
The runner repeats both checks before binding its build receipt.

### Required corrections identified

1. An initial duplicate `("bytes", "f7")` dispatch arm is unreachable and must
   be removed before strict Clippy/source freeze.
2. Initial native and payload final-state models checked values and occupancy,
   but not deadlines. In particular, the new all-TTL/mixed-TTL transactions
   would accept an implementation accidentally clearing every deadline. The
   payload renewal model must verify the exact final deadline of every visited
   key, including warmup. Add outside-timing metadata observation and an
   independent expected-deadline model before calling these exact TTL results.
3. Initial `large_payload` only generated bytes modulo 256; keys separated by
   256 therefore had equal payloads. Embed the complete u64 key identity so
   incorrect relocation cannot be hidden by equal expected contents.
4. The inherited byte read checksum consumes length and endpoints; its
   projection deliberately ignores the changed-byte version and repeats for
   keys separated by 256. Complete final-state byte verification remains valid,
   but that projection is not a correct-key or concurrent-history oracle for
   each read. Validate the embedded full key identity inside each timed borrowed
   read with equal work for all engines, and keep the history-proof limitation.

The parent was notified of these findings before any formal measurement. The
subsequent diff review verified all four corrections: one F7 dispatch arm,
outside-timing deadline checks with the complete warmup/measurement renewal
sequence, full key bytes in large payloads, and `inspect_key` checking the full
embedded identity in each timed byte read. Payload deadlines are derived from
the complete touched-key set; untouched keys retain the setup deadline.

Reviewed corrected harness SHA-256:
`0a0e4f15aa4ccbca64ce0db587e071fff0873a3d9d45e3a2bc5678d565995df3`.
Reviewed runner SHA-256:
`81f26319ea00f4733ef57021faa2d2ca970bda2dd4d2d5d22ebc63a501bb5bd0`.
No remaining source-review blocker was found in that corrected harness. The
actual compiled identity must still be bound by the parent's build receipt.

### Operations and timing boundaries

- New W11 uses entirely permanent records and measures a full sweep. W12 uses
  zero budget. The latter may optimize to no engine work; its ratio is only a
  zero-budget boundary result and is not ordinary-path or maintenance speedup.
- W13 has finite deadlines on all records. W14 has them on even keys only;
  pairing `k` with `k ^ 1` therefore includes one finite and one permanent entry
  in every transaction. Both use full declared-key transactions and retain
  existing deadlines while modifying the same values.
- Sparse expiry charges the same scalar-copy TTL update, complete sweep and
  reinsertion for all native engines. Dense expiry charges the full N-record
  rearm/sweep/reinsert batch. Neither is a metadata-setter-only microbenchmark.
- Payload renewal compares the old public update API's necessary Vec clone
  against the new metadata-only API. This is explicitly API work elimination,
  not equal-index algorithm speed. Cancellation/rearm is two full calls per
  measured cycle, and both are included inside its interval.
- Throughput and latency run in separate processes. Each native elapsed/CPU
  interval includes the complete action loop; setup, warmup, final state checks
  and histogram sorting are outside that interval.
- Byte workers allocate latency capacity before their ready barrier. Wall/CPU
  timing includes go/done barriers and all completed fixed-count work. Early
  workers stay in the done barrier rather than tearing down during later work.
  This is a fixed-count closed loop, not a fixed-arrival latency guarantee.
- Memory endpoints include harness keys, traces, samples, allocator and worker
  state. Peak RSS is lifetime process state, not engine-only live bytes. Native
  Drop is synchronous; Kevy's final store-drop read may overlap its teardown.
- Histograms retain every measured integer-nanosecond observation. Nearest-rank
  code is correct for the configured finite sizes. P99.9 is null below 100,000
  samples. The runner verifies histogram order/counts and recomputes all
  reported quantiles, both pooled and per worker. Dense expiry and lifecycle
  have no formal latency pass.

### Runner checks accepted at source-review stage

The runner hashes declared sources before/after its own locked Rust 1.100.0
build, binds the actual output ELF and log, verifies sources and ELF before
each run, serializes against the project's shared measurement lock, and fixes
task order with a deterministic shuffled repetition plan. Each failure keeps
stdout/stderr and partial observations and stops without automatic retry.
It checks operation/sample counts and preserves exact histograms. Completed
run counts, recomputed aggregates and final source/ELF identities still require
a completed-campaign audit. Three repeats and a shared guest do not establish
physical exclusivity or an SLO certification.

## Independent review of direct, heap and mature-wheel controls

Reviewed `controls/src/main.rs`, SHA-256
`979e6a17f723889513290e184071a3cfc793c524c92cef8ffdfff8910a1a4098`,
the unchanged Tokio wheel modules, their adapter and README. All four source
files/license matched the byte counts and SHA-256 values in the checked source
manifest. The upstream commit is
`5ec9e6b8d5a7111fe9cd35a637bd8b4e4eb1e483` (Tokio-util 0.7.20). Source retrieval
provenance belongs to the separate prior-art/source record.

**No correctness or stated-scope fairness blocker found.** These controls are
single-threaded logical-time index components and must remain separate from the
full native/concurrent/durable engine measurements.

The reviewer separately ran `cargo +1.100.0 test --offline --locked
--manifest-path research/ttl-minimum-cost/controls/Cargo.toml`: all four tests
passed in 3.55 seconds, including both upstream level tests and the two adapter
oracle/boundary tests. No performance command was executed.

### Identity, cancellation and exact-time behavior

The indexed heap has exactly one node per finite timer. A record owns its node
index, and every heap swap updates both node positions. Removal swap-removes the
heap position, repairs that replacement, clears the removed arena slot and only
then returns its ID to the free list. Deadline changes repair in the appropriate
direction. Cancellation eagerly removes the timer, so no old timer can target a
subsequent incarnation through a stale reused ID.

The wheel adapter unlinks an existing ID before replacing its deadline or
returning the slot to its free list. Its doubly-linked adapter updates both
neighbor links and the bucket head. The unchanged core owns occupancy bits and
cascade transitions. Each sweep polls until None; consequently its elapsed
frontier reaches the supplied `now` only after all due entries are removed.
Subsequent future insertion uses a deadline later than that frontier. The
adapter does not call `peek_earliest`, so its linear bucket search is not hidden
in the measured ordinary poll/update path.

All three models reject renewal of a logically expired resident and eagerly
remove a newly assigned elapsed deadline under the same explicit contract.
Reads check `now < deadline`; sweep uses `deadline <= now`. The wheel performs
no rounding: one supplied integer tick is one nanosecond. Its finite horizon
is `(1 << 36) - 1` ticks (about 68.72 seconds). The benchmark's deadlines are
within that common finite domain; this is not an arbitrary-range Instant
implementation and must not be marketed as a general replacement.

### Complete trace and final drain

Every strategy executes the same generated operation stream, with arbitrary
16-byte exact keys, the same hasher, value representation and initial state.
The independent BTreeMap oracle replays reads, renewals, cancellation, puts and
sweeps. Formal runs compare an order-sensitive return checksum and exact final
key/value-byte/deadline/residency state; test runs additionally check every
intermediate prefix.

Work is rounded to complete cycles and actual counts are reported. The final
sweep at `FAR + trace_length + 1` is strictly beyond every finite deadline
generated by all six workloads and remains inside the timed action loop. It
reclaims the remaining timers, including the cold far-future majority in
`renew-min`. Permanent records remain resident. Retained empty map, arena,
free-list and heap capacities remain allocated and are reported; they are not
silently rebuilt or freed before the memory observation.

`renew-min` intentionally extends the earliest deadline before every old bound
and forces the direct strategy to repay its conservative-summary scan debt.
Sparse and burst workloads include re-creation after expiration. Throughput
includes complete map/index actions and checksum processing; latency samples
include the action/black-box boundary, while per-kind distributions and the
final drain preserve slow maintenance observations. These are fixed traces,
without a separate steady-state warmup claim.

### Memory and no-TTL work

Direct `Record<()>` has no resident timer-handle field. Heap/wheel
`Record<usize>` retain the handle needed for cancellation, even on no-TTL keys.
The larger record layout, native map operations, timer-node storage, free-list
capacity and heap repair/cascade work are therefore charged rather than
normalized away. The no-TTL workload measures ordinary reads, idempotent
cancellation and maintenance on permanent records.

`index_struct_bytes` is only an inline Rust type size: the wheel owns boxed
levels, so that field does not include its six 64-slot allocations. Actual
RSS/PSS includes them, as well as common trace, oracle and allocator state.
Neither the nominal struct/record sizes nor capacity products alone are
allocator-usable bytes. Do not infer production engine memory ratios from this
component's endpoint measurements.

Per-kind exact integer histograms retain sweep observations even when there are
too few for P99.9. A pooled P99.9 can conceal rare maintenance classes; report
the sweep count and its tail availability separately. The source applies the
100,000-observation P99.9 threshold to each distribution independently.

## C2 transaction proposal after retained C1 adverse evidence

After C1 completed, the parent reported finite/mixed-TTL transaction regressions
alongside a no-TTL transaction improvement. Those source-bound C1 measurements
remain evidence; the following is a proposed new implementation, not a rewrite
of those results.

The proposed transaction uses the already resolved bucket indices to form
`[Option<&Record<K,V>>; N]`. A short-circuit `any` checks whether any protected
resident has a finite deadline. Only then is one `Instant::now` sampled. All
records subsequently use the original pure `Record::at(now)` predicate. When
every resident is permanent or absent, the existing immutable `expiry_origin`
may serve as an unused Instant placeholder.

**The proposal is semantically sound under the existing contract.** The complete
key set is locked before pointer collection; no concurrent store operation can
change those records or deadlines during the predicate and callback. A finite
record always causes a real post-admission sample, shared by every finite record.
When none exists, the output is independent of time, so any actual instant in
the protected interval supplies a valid semantic observation despite the unused
implementation placeholder. The placeholder must never become a finite TTL
comparison or an externally reported observation timestamp.

The temporary references own nothing and cannot outlive the guards. Their last
use is the construction of callback entries; Rust's normal non-lexical lifetimes
allow those borrows to end before publication mutably accesses buckets. The
change does not move or clone native values, weaken the callback result lifetime
or alter transaction index invalidation rules.

The extra work is explicit: an N-reference temporary and an `any` pass. An
all-permanent set inspects all N entries; a finite first entry stops that pass
immediately. This can remove mutable Option state and its conditional
initialization from each finite-record check, but it does not prove lower cost
for arbitrary N or erase an additional pointer/deadline traversal. Same-binary
complete operation measurements must decide. No new heap allocation or persistent
store field is required; this is local transaction work only.

No shorter alternative reviewed here simultaneously eliminates the mutable
per-finite observation branch and preserves one shared time without either a
pre-check or duplicated timed/untimed mapping loops. Calling `live` independently
remains invalid. Broad adoption must retain the finite/mixed cases and state the
measured transaction sizes rather than extrapolating a two-key result to large
declared sets.
