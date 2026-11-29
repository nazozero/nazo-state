# Transaction retirement: implementation and semantic admission

Reviewer role: implementation author. This is source reasoning and executed
correctness admission, not an independent performance review or adoption verdict.
The parent is F's `ac8f724` tree, which already contains the final round-seven
rejected-candidate Drop correction. No prior benchmark is attributed to this
new source.

## Concrete deleted work

Before this change, every non-Keep transaction allocated both
`Vec<V>::with_capacity(N)` and `Vec<Record<K, V>>::with_capacity(N)` after the
commit hook. Replacements used the former; actual deletions used the latter.
Insertion-only transactions used neither container. These allocations occurred
while all affected shards were exclusively held.

The production-only patch is [retirement-production.patch](retirement-production.patch):
**17 added lines, 10 removed lines** in `Store::transact`. It makes the already
required `[Change<V>; N]` mutable, swaps replaced values into their own staged
slots, and drops that array after every guard has been released. An actual
deletion still retires the complete record, but its Vec is initialized empty
and reserves N entries only when the first existing record is removed.

No lock policy, guard container, hash, transaction location reuse, TTL summary,
clock, publication order, public type or runtime mode changes. `retired_values`
is removed; it is not replaced by another auxiliary structure.

Expected allocation consequences, to be measured independently by the census:

| Transaction changes | Prior retirement buffers | New retirement buffers |
| --- | ---: | ---: |
| Only Keep | 0 | 0 |
| Replacements, insertions, or missing-key Deletes; no actual Delete | 2 | 0 |
| At least one actual Delete | 2 | 1 |

These are source-level requested buffers, not yet a malloc count, RSS reduction,
or performance result. The unchanged guard Vec and all real payload/key
allocations remain part of the full path.

## Ownership and publication reasoning

1. Keys are hashed, checked for duplicates, and locked in the same global shard
   order. The callback still executes exactly once against one locked view.
2. `before_publish(&keys, &changes)` observes the original, unmodified staged
   changes. It completes before the first swap, removal or insertion. Durable
   encoding and sync-before-publication are therefore unchanged.
3. For an existing Put, `mem::swap` puts the new V into the table and the old V
   into the same `Change::Put` slot. Neither owner is cloned or dropped. Each
   distinct key is visited once, so the slot cannot be reused a second time.
4. For an absent Put, `mem::replace(change, Change::Keep)` extracts its owned V
   for insertion. Its slot then owns no value. Only that key's owned query key
   is taken from the existing key array.
5. A successful Delete transfers its complete K/V record into the retirement
   Vec. At most N records can be removed, and the Vec is never drained in the
   loop, so `is_empty()` identifies its first successful removal. One
   `reserve_exact(N)` provides enough capacity for every remaining removal.
6. Insertions and removals invalidate the same shard's saved bucket indices
   exactly as before. Subsequent operations on that shard find the key again.
7. After all publication work, the guard Vec is explicitly dropped. Only then
   are the changed array and removed-record Vec dropped. Normal return remains
   synchronous with all retired native destruction. Existing query-key cleanup
   also remains after the explicit guard release.

The array now specifies left-to-right destruction of its elements. The old Vec
did not expose a public destruction-order guarantee. The existing broad phase
order is retained: replaced values before removed records, all outside locks
and before return. No per-key destructor ordering is added to the API contract.

AllKeep/N=0 and duplicate rejection retain their existing early exits. Callback
panic still applies no returned changes; callback-local cleanup is still user
code under the existing guard. The no-panic/no-reentrancy requirements for
Hash/Eq/Drop are unchanged. In particular, a failed encoding/commit hook still
unwinds its owned staged V and result R under the preexisting lock scope. This
patch does **not** claim that error-path Drop was moved outside locks.

## Executed validation

The exact compiler is Rust **1.100.0**, commit `0ef1bc386`, LLVM 23.1.5. Source
digests, exact commands, exit status, log hashes, and two initial disk-full
compilation failures are recorded in [RETIREMENT_VALIDATION.json](RETIREMENT_VALIDATION.json).
Those failed builds executed no tests. The successful compiler target was moved
to scratch tmpfs to avoid exhausting the workspace; this is not a performance
or physical-storage result.

| Gate | Result |
| --- | --- |
| `cargo check --offline --all-features` | Passed |
| Full debug all-features tests | 59 ordinary tests and 2 doctests passed; 3 existing subprocess entrypoints ignored |
| New release integration tests | 4 passed |
| New release native failed-commit test | 1 passed |
| Strict Clippy, all targets/all features | Passed |
| Rustfmt and patch whitespace | Passed |

The new integration file is `tests/round8_retirement.rs`:

- **Collisions, growth and native ownership:** 48 eight-key transactions on one
  fully colliding shard. Early insertions and real deletions precede subsequent
  access to existing keys, forcing the inherited index-invalidation path. Native
  K and V are non-Clone; V contains 4 KiB inline bytes plus an owned Vec and
  String. Every observation is checked against a sequential map, every payload
  is checked, and all 630 constructed key/value owners are destroyed once.
- **Paused replacement and deletion Drop:** each path pauses a retired native
  destructor. Another transaction spanning both shards can read the complete
  published state and write while the first caller has not returned. After
  release, the original transaction completes. The timeout is a positive
  progress failure bound, not a latency measurement.
- **Concurrent atomic publication:** two barrier-started writers use opposite
  shard orders; a third thread reads an atomic pair. A total of 512 native pair
  replacements preserve the invariant, and all 1,026 value owners are destroyed
  once after the store is dropped.
- **Keep, callback panic, duplicate, TTL, N=0:** live/expired visibility,
  returned native ownership, no callback on duplicates, abort before publication,
  and cleanup after a later successful transaction remain correct.

The private `store::tests::failed_transaction_drops_staged_native_owners_without_publication`
also returns a failed commit hook after staging a non-Clone replacement and
Delete plus a separate owned result R. Both stored owners survive; the candidate
and unused result are destroyed once; no change is published. Existing durable
reopen, crash-recovery, checkpoint, linearizability and round-seven rejected-Drop
tests pass in the full debug run.

## Performance questions still open

The swap keeps old values in mandatory staged storage and removes heap retirement
storage. It does not prove that optimized code performs fewer value moves:
`mem::swap`, the retained array lifetime, stack usage and insertion extraction
can change generated code, especially for a large inline V. The 4 KiB semantic
test only proves its tested ownership/content behavior. Full-path replacement,
actual-deletion, insertion/churn, mixed Keep/Put/Delete, and large-inline-value
measurements remain required; throughput, CPU, and P99/P99.9 must be considered
together. Parent scalar/native/byte controls must retain their exact source
identities and prior negative results.

This review author ran no timing experiment. The root's separately frozen
harness, allocation census, and whole-path campaign decide whether this small
candidate should be delivered for adoption or retained as another negative
result.
