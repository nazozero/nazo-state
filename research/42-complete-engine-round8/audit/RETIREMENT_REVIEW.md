# Independent review: reuse staged ownership for transaction retirement

Reviewer: Q-restoration / independent census agent. The reviewer did not author
the production change or its root integration tests. The reviewer authored the
separate allocation/lifetime census and checked the complete changed source.
This is internal cross-review, not external certification.

## Bound source and decision

F7 control: `ac8f72426d1563c524b933df5c50b9980f461033`, exported directly with
`git show` into `control_store.rs`, SHA-256
`6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9`.

Final reviewed `src/store.rs`: SHA-256
`7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae`.
`../census/final.patch` records the exact change from that F7 control.

**No new correctness blocker found in the final scoped change.** Actual
release/LTO allocator observations verify removal of retirement allocations on
the measured paths. The initial lazy-delete implementation increased requested
bytes; this was detected, retained, and corrected before source freeze. A
throughput, CPU, RSS/PSS or tail improvement is not inferred from these counts.

## What changed and why ownership remains exact

The callback still constructs `[Change<V>; N]` exactly once. Instead of consuming
that array and allocating a second `Vec<V>` for replaced values, the publication
loop borrows each Change mutably:

- Existing Put swaps the table's current V with the staged replacement. The
  table now owns the new V; the existing Change::Put owns the old V. No clone,
  destructor, second owner, or owner pointer is introduced by swap.
- Missing Put replaces its Change with Keep and moves its K/V into the table.
  This consumes the staged owner exactly once; dropping the Change later cannot
  destroy the newly inserted table value.
- A real Delete moves the complete removed Record into `retired_records`.
  The first real deletion reserves exactly N records; subsequent deletions use
  that same capacity. There can be at most N removed records in an N-key
  transaction. No-op deletion allocates no retirement vector.
- Keep and remaining Delete variants contain no V to destroy.

The successful path explicitly drops the entire lock vector before either the
changes array or removed records. Replaced old values therefore remain alive
through every publication and every protected borrow, and are synchronously
destroyed before the public transaction call returns. Replaced values remain
ordered by input index, followed by removed records, matching the prior two
retirement-vector groups. No stronger destructor ordering is needed by the
public contract.

Ordinary movable non-Clone values remain supported. Moving an owning Vec/String
header does not clone its heap payload. This change creates no permanent-address
promise and supplies no guarantee for a self-referential value that was not
legal to move under the existing API.

## Unchanged obligations checked

The guard Vec is retained. Sorted, deduplicated shard admission, the complete
declared footprint, one post-admission TTL observation, duplicate-key rejection,
FnOnce callback, and publish-before-unlock order are unchanged.

Saved bucket locations are still invalidated after a true insertion/removal in
that shard. The new retirement container does not move the table. Same-shard
insertions followed by existing-key replacements still use the established
re-find path, including exact collisions and capacity growth.

The existing TTL lower-bound update remains after successful before_publish
and under the shard guard. Current deadlines are assigned from the original
staged Put before ownership swaps; stale private deadline metadata in an old
Change is never used to update the table, a gate, or a log again.

The durability hook sees the unmodified original staged array and completes
before any ownership swap. Serialization or commit failure returns before
publication. The hook is not called on the retirement array. The WAL, sync,
recovery, and failed-I/O policy are untouched.

Callback panic still occurs before publication. Existing staged-owner Drop
during a commit-error/unwind path may happen while guards are held; this patch
does not claim to change that separate behavior. Hash/Eq/destructors retain the
existing no-panic/no-reentry assumptions, and allocation failure does not acquire
a new recoverable transaction-rollback guarantee. The first deletion allocation
is deferred, so it must not be described as a proof that every post-sync failure
leaves in-memory state unchanged.

## Negative cases that informed review

1. Dropping or overwriting a staged Put after swapping would destroy the old
   owner under a guard. The actual loop leaves it in the array until after
   `drop(locked)`.
2. Failing to replace a missing Put by Keep would leave an extra staged owner.
   The actual implementation moves out through `mem::replace` before insertion.
3. Unlocking each shard as it is processed could expose partial publication or
   retire an owner before another declared borrow ends. The actual code retains
   all guards and releases the complete vector only after the loop.
4. Treating a saved bucket index as stable after insertion/removal could target
   a different native owner. The inherited per-shard stable flags remain.
5. `Vec::new()` followed directly by push used a four-record initial capacity
   for this concrete layout. On two-key delete/mixed paths, fewer allocation
   events nevertheless requested **192 rather than 128 bytes per transaction**.
   The final first-real-delete `reserve_exact(N)` removes that observed
   regression without allocating on non-delete paths or adding an owner layer.

## Independent executable evidence

The census uses the real crate and the exported F7 Store in one release binary,
with thin LTO and one codegen unit. A thread-local System allocator wrapper
counts actual calls and requested sizes, so compiler removal of an unused
allocation would be reflected in the result. Counts are not deduced from source
or multiplied from type sizes.

Each case runs 256 two-key transactions. Keys and native non-Clone values have
no per-operation heap payload; the table is preallocated outside the counting
interval. All observed allocations and deallocations balance, with zero realloc
in these cases. Exact callback observations, final values, resident counts and
native creation/destruction accounting are verified.

| Case | F7 allocations / bytes per tx | Initial lazy Vec | Final bounded lazy reserve |
|---|---:|---:|---:|
| Replace two existing values | 3 / 128 | 1 / 32 | 1 / 32 |
| Insert two new values | 3 / 128 | 1 / 32 | 1 / 32 |
| Delete two existing values | 3 / 128 | 2 / 192 | 2 / 112 |
| Replace one, delete one | 3 / 128 | 2 / 192 | 2 / 112 |
| Keep both | 1 / 32 | 1 / 32 | 1 / 32 |
| Delete two absent keys | 3 / 128 | 1 / 32 | 1 / 32 |

Sources: `../census/lazy-min4.jsonl`, `lazy-min4-receipt.json`,
`lazy-min4.patch`, and `final.jsonl`, `final-receipt.json`, `final.patch`.
The initial and final result sets identify different exact source hashes;
the initial unfavorable bytes were not discarded or attributed to final code.

The same tool also performs 12 finite synchronization checks: F7/current ×
replace/delete/mixed × same/distinct shard. A destructor blocks on a channel;
an independent thread must acquire the entire original declared key set and
see the complete new state before that destructor is released. The original
caller must remain waiting. Destructors do not reenter the store. All checks
pass, and every created native identity is destroyed exactly once.

The author-owned `tests/round8_transaction_retirement.rs` was additionally read:
it exercises real 257-byte heap ownership, exact buffer identity through
collision/growth/mixed operations, an expired native record, and durable
serialization-failure/reopen behavior. Its execution receipts belong to the
author's separate validation, not this review's independent claim.

## Remaining performance boundary

The final change removes concrete allocation calls and requested bytes on these
paths; it does not remove the guard allocation or actual deletion storage.
Default table capacity, fresh-query hashing, exact Eq, TTL clocks, persistence
serialization/sync, and real user payload allocation remain charged elsewhere.
Large inline V swaps, large N stack/code generation, contention, and full
destructor cost require the complete-path measurements. No PMU, physical memory
traffic, fixed-load CPU, or P95/P99/P99.9 result follows from this census.

The source is suitable for the parent's frozen complete-path comparison under
those boundaries. The census is not evidence that Nazo-State already beats
Kevy Embedded, Redis, or Valkey overall.
