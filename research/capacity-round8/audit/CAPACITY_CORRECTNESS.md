# Explicit capacity maintenance: independent correctness review

Reviewer: `/root/experiment_review`. The reviewer authored the five tests below,
not the maintenance implementation or benchmark. The only source-file edit by
this reviewer is an appended `#[cfg(test)] mod capacity_tests` in `src/store.rs`;
the durable tests are in the new `tests/storage_capacity.rs`. No performance
experiment was run for this review.

## Implementation boundary

`Store::shrink_to_fit` obtains one shard write guard at a time and invokes
hashbrown 0.17.2's existing `HashTable::shrink_to_fit` with the record's cached
hash. The guard's lifetime ends at that iteration's statement. It does not
change logical records, deadlines, expiration summaries, the WAL, the default
hasher or ordinary-operation code. No user callback is invoked.

Only physical layout changes. Existing scoped borrows and transactions retain
their shard locks while they can observe a record/bucket, so maintenance cannot
move that shard's record during such a borrow. No new stable-address guarantee
is introduced. Bucket positions may change, but an active transaction's cached
positions cannot overlap relocation while its corresponding guards are held.
Across shards this is explicitly non-atomic; a concurrent writer
can grow a shard again before maintenance of later shards ends. The public
documentation describes blocking, movement, allocation and regrowth costs.

The durable wrapper performs the same pre-operation healthy check used by the
existing maintenance APIs and delegates to the in-memory operation. It does not
claim that an unrelated concurrent I/O failure cannot occur after that check.
Because maintenance publishes no logical change, it neither appends nor syncs a
new journal record. The checked implementation introduces no new lock-order
cycle: it holds one shard guard, never a journal guard, and drops it before
advancing.

## Added discriminating tests

| Test | Verified risk |
|---|---|
| `explicit_shrink_releases_spare_and_empty_table_allocations` | Actual `allocation_size()` falls after reducing 256 residents to 16 in 16 shards; a repeated shrink is idempotent; delete alone retains the compacted table; shrinking empty tables yields zero table allocation; insertion succeeds afterwards |
| `cached_hash_shrink_preserves_collision_identity_and_prepared_queries` | All 64 distinct keys have the same full hash; 16 survivors retain their exact identity and every payload byte after shrink; values contain a 4096-byte payload, require 256-byte alignment and are non-Clone; maintenance is forbidden from calling user Hash/Eq and counters remain unchanged; the pre-existing PreparedRead remains valid and adds no new hash; every value is dropped exactly once |
| `shrink_preserves_deadlines_and_keeps_expired_residents` | Expired, future and unbounded entries retain exact deadlines and the atomic expiry summary; shrink does not remove the expired resident; ordinary reads still enforce expiry and a later sweep removes exactly that entry |
| `shrink_leaves_wal_unchanged_and_allows_transactions_and_recovery` | Complete WAL bytes, not just length, remain identical across two shrink calls; expired residents remain physically present before reopen; subsequent structural transactions and growth append normally; PreparedRead observes deletion; reopen preserves every live byte and omits expired/deleted identities |
| `shrink_rejects_a_failed_journal` | A real checkpoint failure poisons the journal, and the new public durable maintenance API rejects it |

The aligned native Drop counter is deliberately confined to shrink correctness
tests. It is not a valid no-Drop type for the separate sweep-performance
candidate. That candidate requires genuinely plain scalar/array types for its
`needs_drop == false` measurements.

## Validation

Exact Rust 1.100.0 toolchain supplied by the task, Edition 2024, offline locked
dependencies. `CARGO_TARGET_DIR=/tmp/nazo-q8-capacity-tests`; the dependency cache
was reused but no source dependency was edited.

- Debug: three capacity unit tests and two durable capacity tests passed.
- Release: the same five tests passed.
- `cargo clippy --offline --locked --all-features --tests -- -D warnings` passed,
  including the unit-test module and all current integration-test targets.
- Rustfmt check for `src/store.rs` and `tests/storage_capacity.rs` passed. Only
  formatting within the appended/new test code was changed; the production file
  was not reformatted wholesale.

Source fingerprints and exact command suffixes are in `CAPACITY_VALIDATION.json`.
These are correctness checks, not a timing campaign. They do not establish
allocator RSS release, a memory/performance tradeoff, physical isolation,
crash/power-loss equivalence, or the durability of a newly changed protocol.
The persistence protocol was not changed. The separate full-path measurements
must decide when explicit maintenance is worthwhile; there is no automatic
shrink policy in this patch.

**Review decision:** no correctness blocker found in the reviewed explicit
maintenance implementation. The tested geometry is the pinned mature
hashbrown's physical table allocation, not its tombstone-sensitive logical
capacity. No additional container, metadata or ordinary-operation maintenance
is justified by this review.
