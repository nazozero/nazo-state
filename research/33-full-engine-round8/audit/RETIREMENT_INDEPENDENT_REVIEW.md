# Independent review: reuse staged values for transaction retirement

## Decision and reviewer separation

**No correctness blocker found for the stated Store contract. Admit this source
for the frozen whole-path experiment; performance adoption remains undecided.**

This reviewer did not author the production patch or its root integration tests.
The reviewer authored the separate round-eight full-path harness, so this is
independent production-patch review, not an independent audit of that harness.
No production source or test was changed during this review, and no new timing
or correctness test was run. Existing test receipts were checked against their
actual source/log hashes; ownership reasoning and census arithmetic were
independently inspected below.

Reviewed source identities:

| Input | SHA-256 |
| --- | --- |
| `src/store.rs` | `df582df8ad5d5e9d7067ce7f709736d3406cef93131e7239bc74002b01f9613b` |
| `tests/round8_retirement.rs` | `cde12b3dcd937774b51782820f018deef49a21ee048fbe44d062573747105924` |
| Fixed parent `ac8f724` Store copy | `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9` |

The only production change is in `Store::transact`: the existing staged array
retains replaced values until unlock, and the deleted-record vector allocates
only when a real deletion first occurs. The separate new private test accounts
for the remaining `src/store.rs` diff.

## Ownership, publication and destruction

Before mutation, each staged Put owns one new V and each resident record owns
one old V. The commit hook sees this original staged state. On a hit,
`mem::swap(&mut entry.value, value)` transfers the new V to the record and the
old V to the same staged Put slot without cloning, freeing or invoking user
Drop. The two mutable references are disjoint: one is in the locked table and
the other in the callback-returned array. A declared key is visited once, since
duplicate identities are rejected before callback entry.

On a miss, replacing the staged Change with Keep moves the new V into insertion;
the array slot thereafter owns no V. The corresponding owned query key is taken
exactly once. A Delete transfers the complete resident K/V record into the
retirement vector. Missing Deletes have no retired owner and do not allocate.
Retirement is neither discarded nor delegated to a background queue.

The normal completion sequence remains: publish every change under all guards,
release every guard, destroy replacement owners, destroy removed records, then
return R and clean up retained query keys. The staged array's Put elements now
provide the replacement phase. The old vector and the new array need not be
advertised as a per-key destructor-order contract: the public API did not
promise such an ordering. All retired owners remain synchronously destroyed
before normal return, and the broad replacement-before-deletion phase is kept.

An old borrowed value cannot survive writer admission through this API; read
callbacks hold their shard guard and cannot return a borrow. After release,
new readers access new resident owners, while the old owners are private to the
transaction's stack array/vector. No new lifetime protocol, reference count or
unsafe code is required. Native address stability is not promised by Store;
this patch does not add such a promise.

## Const N, shard indices and capacity

- N=0 reaches the unchanged all-Keep early return after invoking the callback;
  no retirement vector reserve or indexed iteration occurs. The test includes
  `transaction([], |_| ([], 9))`.
- For N>0, at most N successful removals can occur. `retired_records` starts empty
  and is never drained during the publication loop. Its first successful Delete
  reserves exactly N entries before removal; every later successful Delete sees
  it nonempty, so no additional reserve is required.
- If there are no actual deletions, `Vec::new` allocates nothing. This includes
  replacement-only and insertion-only transactions, and missing-key Deletes.
- Existing bucket indices remain valid across value/deadline swaps. Structural
  insertion or removal still sets `stable[position] = false`; later keys in that
  same locked shard are located again. Changes to iteration ownership do not
  change the precomputed shard positions or global lock acquisition order.
- The candidate still uses the original guard Vec. It does not revive the
  previously rejected stack-guard-array candidate.

The new collision test uses one shard, exact full hash collisions, repeated
growth, deletion before later accesses, native non-Clone keys, and a V containing
4 KiB inline bytes plus owned Vec/String. It checks final state against an
independent map and records each key/value owner's Drop. This directly exercises
the relevant index invalidation and ownership paths. It is a finite test, not a
proof for every N, allocator or possible workload.

## Error, panic, TTL and durable boundaries

The before-publish hook remains before any swap, extraction, removal, insertion
or expiry-summary update. An Err preserves all resident values and destroys
staged V and R under the **existing** lexical guard scope. A panic in this hook
also unwinds before publication. The new private test checks Err, returned-owned
R and exact Drop; the source ordering establishes the corresponding pre-mutation
panic boundary. The patch does not claim that failed commit/encoding cleanup
has moved outside locks.

A user callback panic still publishes no returned changes. Its own local
cleanup runs where the callback runs, under existing locks. Hash/Eq/Drop retain
the stated no-panic/no-reentrancy requirement. Panicking user destructors,
allocator aborts and arbitrary interior mutation are not newly promised rollback
cases. Lazy deletion allocation occurs later than the old eager allocation;
this is not a new guarantee of recovery from an allocator failure after partial
publication. The existing insert/grow paths already have such allocation points.

Expired residents are still visible as absent to the callback and still own a V
until replaced, deleted, swept or dropped. Replacing one swaps and retires that
real old owner. Deadline assignment, expiry-summary notification, transaction
observation time and clock placement are unchanged. Durable encoding consumes
references to the original new changes before publication; the later array reuse
therefore cannot serialize old retired values. Sync-before-publication and the
normal post-transaction health check are unchanged.

## Existing tests and independently checked census

Every hash listed in `RETIREMENT_VALIDATION.json` matched its current source/log
file. The receipt records the author's successful full debug tests, four new
release integration tests, one release failed-commit test and strict Clippy.
This review inspected those tests and the logs, without representing them as a
new independent execution. The blocking-Drop test observes a complete published
state and another two-shard transaction's progress while the original caller
remains inside either a replaced or deleted destructor. Opposite-order writers
and atomic pair readers cover the preserved global lock order and visibility.

The allocation census was independently recalculated from all 144 CSV rows:
48 conditions each have three identical count observations; all report zero
reallocations, 342 constructed values are destroyed, and every final live count
is zero. Its CSV digest matches `census/RECEIPT.json`. The census uses per-object
Drop ids in addition to aggregate conservation.

| Overwrite pair | Baseline alloc calls / requested bytes | Candidate alloc calls / requested bytes |
| --- | ---: | ---: |
| Scalar, V=8 B | 3 / 128 | 1 / 32 |
| Vec64 owner, V=32 B | 5 / 352 | 3 / 160 |
| Inline4096 owner, V=4,104 B | 3 / 16,512 | 1 / 32 |

The remaining 32 B allocation is the unchanged two-key guard vector. Actual
Delete cases retain one record retirement allocation. These are requested
allocator calls/bytes during the complete public operation, including real new
payload allocation and old payload destruction. They are not RSS, memory-bus
traffic, CPU or latency measurements.

## Actual large-value movement remains a cost

A read-only inspection of the **census** release ELF was also performed after
verifying its SHA-256 against the census receipt. The concise instruction
excerpts and identities are in `RETIREMENT_INLINE_CODEGEN.json`.

In this exact instrumented executable, the existing-inline-value candidate path
uses a real SIMD exchange loop at `0x2db20`–`0x2db87`, followed by an 8-byte tail.
The loop processes 4,096 bytes, reading and writing both table and staged ranges;
the value is not replaced by a scalar marker and no Box substitutes for the
inline array. The parent replacement path contains three 4,104-byte memcpy calls
for its replacement/retirement handling (`0x22d24`, `0x22d32`, `0x22d87`). The
candidate also has an 8,240-byte array move associated with `drop(changes)` after
unlock (`0x2de7e`). Thus removing the heap vector does not remove all value moves.

These excerpts demonstrate executable work and a possible shift of copying out
of the locked portion. They do **not** establish the dynamic total bytes moved,
cache-line transfers, throughput or tail improvement. Inlining, caller stack
layout, drop glue and the census instrumentation can change code generation.
The uninstrumented frozen campaign ELF and whole operations remain the authority
for adoption, especially the 4 KiB inline replacement/churn cases. An allocation
reduction must not be used to override a full-path regression.
