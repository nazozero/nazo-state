# TTL minimum-cost research: independent source and semantics review

Research date: 2026-11-30 (Asia/Shanghai). This review performs no performance measurements and changes no engine or competitor source. It supports nazo-state #50 and the handoff to F #42.

## Fixed inheritance

- Main Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
- F round 7: `ac8f724`, restored locally by the parent. The reviewed implementation has `HashTable<Record<K,V>>`, inline exact `Option<Instant>`, a separate atomic lower bound in each aligned shard, and a store-local time origin.
- [#5 final checkpoint](https://github.com/nazozero/nazo-state/issues/5): `9353124e2b9ad346e434d823a42eb5c6b073d64f`, source experiment `36367bb76f39c442255c6cd2c212ca1cd66927bc`. It established the conservative minimum invariant, sparse-expiry gains, and the repeatedly extended former minimum counterexample. The 1,150 old runs are completed evidence, not a new run list.
- [#11](https://github.com/nazozero/nazo-state/issues/11) remains open: metadata-only TTL mutation must preserve native non-Clone V and recovery semantics; `Change` in the fixed original Baseline had no TTL-only variant. A comparison that avoids reconstructing V is an API improvement, not evidence that an expiration index is faster.
- [#12](https://github.com/nazozero/nazo-state/issues/12) remains open: value-only concurrent upward repair loses an earlier update even with release/acquire. Starting at stale summary 3, writer inserts 5 but min(3,5)=3; cleaner's successful CAS 3→100 misses that update. F's per-shard exclusive lock for all summary publishers avoids this particular interleaving.

## Contract that each comparison must preserve

Exact visibility means: under the protected observation, no deadline is live forever, while a finite deadline is live iff `observed_now < deadline`. A read holding its borrow before expiry may continue beyond the deadline. A timer callback cannot revoke or free that reference; write-lock exclusion still supplies lifetime safety. The callback's observation time need not equal response delivery time.

Physical cleanup is a different operation. Baseline/F `sweep` uses one observation time for the call and a shard-position budget; it does not promise a time or entry-work bound. A due shard can require scanning its complete capacity. Dense bursts necessarily incur all removals, releases and arbitrary owned-value destructors eventually. Moving destruction to a background queue changes completion/retained-memory semantics unless that work is included.

The useful invariant is `summary <= minimum current finite resident deadline`, interpreting no finite resident deadline as infinity. It is permissible for the summary to be early, never late. Insert/shortening lower it, extension/deletion/cancellation may retain an old early bound; a write-locked exact scan can raise it. False positives become actual paid scans, so a renewal benchmark must include its later repair. The original counterexample remains: repeatedly extend the earliest key just before its old deadline, sweep after each old deadline, and obtain repeated full scans without a deletion.

## Lowest necessary costs: scoped reasoning

1. A no-TTL hit or miss has no semantic need to sample a clock or maintain a timer. Nazo and Kevy already short-circuit the ordinary read clock. Removing an already absent clock cannot be claimed as a new gain.
2. A TTL-sensitive observation needs a current enough time observation or a valid proof that the deadline has not passed. A periodically cached timestamp is insufficient for the existing exact monotonic read contract. Tests must queue behind a lock across a deadline.
3. A transaction can share one time sample after all affected locks have been acquired. It has no need for that sample if none of the records it observes has a TTL. A lazy sample must still be shared by every TTL-bearing key; one fresh clock per key violates the single-time transaction contract.
4. Deadline-only mutation need not allocate, copy, serialize or destroy V on the volatile path. It still must validate the current incarnation and live state under exclusion, update the authoritative deadline, and lower any summary when necessary. Cancellation must not revive an expired resident.
5. An exact heap pays ordering work; an indexed heap avoids history-growing stale events. Lazy duplicate heap controls need a bounded compaction rule and must charge it. Heap tie-breaking by full key is unnecessary when the API does not prescribe equal-deadline output order.
6. A timing wheel can provide low timer-maintenance cost, but range, granularity, rescheduling, overflow and output work remain. A mature bitmap wheel skips long empty time ranges; comparing only to a wheel that visits every elapsed tick creates a weak control.
7. Physical memory reclamation is not constant work for arbitrary native resources, and logical deletion is not equal to RSS return. Report objects unlinked, destructors completed, allocation/mapping release and process RSS/PSS separately.

These are deductions under the stated model, not universal word-RAM lower bounds or claims of novelty.

## Mature timing-wheel control acquired

Tokio-util 0.7.20 tag resolves to `5ec9e6b8d5a7111fe9cd35a637bd8b4e4eb1e483`. The exact MIT-licensed wheel kernel is just three std-only files:

- [wheel/mod.rs](https://github.com/tokio-rs/tokio/blob/5ec9e6b8d5a7111fe9cd35a637bd8b4e4eb1e483/tokio-util/src/time/wheel/mod.rs), blob `49d71fd7062349b031d14322b54ca1ea4114b5ab`.
- [wheel/level.rs](https://github.com/tokio-rs/tokio/blob/5ec9e6b8d5a7111fe9cd35a637bd8b4e4eb1e483/tokio-util/src/time/wheel/level.rs), blob `0f62c22fcc2903769c378c387b70ba3e866adcfd`.
- [wheel/stack.rs](https://github.com/tokio-rs/tokio/blob/5ec9e6b8d5a7111fe9cd35a637bd8b4e4eb1e483/tokio-util/src/time/wheel/stack.rs), blob `d07dea219bc7a53371185f97d2cb977b267f9bb8`.
- [LICENSE](https://github.com/tokio-rs/tokio/blob/5ec9e6b8d5a7111fe9cd35a637bd8b4e4eb1e483/LICENSE).

Byte-identical files and SHA-256 provenance are in `controls/src/time/wheel/` beside this memo. The code provides six levels of 64 slots with occupied-bitmaps and `poll_at`/jumping traversal. `Wheel<T: Stack>` takes integer `u64` timestamps and caller-provided storage, so it requires neither Tokio Runtime nor a clock dependency. A module hierarchy `crate::time::wheel` satisfies the original import without editing vendor text.

The adapter should use indexed doubly linked records, as [DelayQueue's Stack](https://github.com/tokio-rs/tokio/blob/5ec9e6b8d5a7111fe9cd35a637bd8b4e4eb1e483/tokio-util/src/time/delay_queue.rs) does: constant-time push/pop/remove; `peek_earliest` scans only the addressed slot and is not used by ordinary poll. Renewal removes under the old deadline before changing it and reinserting. `when <= elapsed` returns `Elapsed`, `when-elapsed > (1<<36)-1` returns `Invalid`; these cases cannot be silently lost.

Its original public DelayQueue uses millisecond normalization and runtime wakeups. The research component may interpret a tick as a nanosecond, preserving exact integer decisions inside the experiment, but then the supported relative horizon is only 68.719476735 seconds. Report it as **unchanged mature Tokio wheel core with local storage adapter and restricted integer-time domain**, not full DelayQueue service performance or a production arbitrary-Instant replacement. The local adapter and all payload lookup/removal work remain in the benchmark cost.

## Kevy Embedded 7.0.0: actual source

The published 7.0.0 crates identify upstream `e756b61f68c90f889757914eed4ebe608e1ea0dd`. Relevant files below were inspected either at that exact ref through GitHub or in the locked registry source. This is a source audit, not a conclusion about hardware latency.

- [clock.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/clock.rs): native `now_ns` uses `Instant::now()` minus a OnceLock epoch, with `Option<NonZeroU64>` deadlines. External-clock mode is a distinct target/feature contract; do not use it only for Kevy in a real-clock engine comparison.
- [entry.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/entry.rs): no-TTL entries skip clock; finite deadlines expire when `deadline <= now`.
- [embedded/shard.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/shard.rs): `fresh_keyspace` deliberately leaves cached-clock mode disabled, including when a background reaper exists. Embedded finite-TTL reads use a fresh clock, not a stale tick value.
- [embedded/ops.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs): use `get_with` as the byte-borrow control. `get` copies owned bytes and is weaker as a zero-copy comparator. `expire`, `persist`, and `ttl_ms` go through write-locked facade paths; journal hooks are part of the public write path.
- [keyspace.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/keyspace.rs): `expire` reads a clock, reaps an expired old record, finds the live record, adjusts its deadline and TTL-bearing count. `persist` similarly refuses expired residents. The source avoids replacing the value. `pttl` is millisecond-valued and may reap.
- [expire.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/expire.rs): `tick_expire` refreshes the clock even before no-TTL checks; `expires==0` avoids all sampling. Otherwise it samples TTL-bearing keys encountered while walking the main map from a rotating start, caps visited entries at eight times target sample count, and repeats while expiry rate is at least 25%, with a three-zero-sample stop. Expired victim keys are cloned and then looked up/removed. This is eventual/budgeted cleanup, not exact complete due enumeration per tick.
- [embedded/store_tick.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_tick.rs): public manual `tick` takes each shard's write lock; enabling unrelated tier/index/persist features may add maintenance work. Use the pinned feature/configuration contract.

### Existing maintenance correction must be inherited

Nazo's [Kevy expiry notification audit](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/docs/kevy-expiry-notifications.md) and `benchmarks/src/kevy_reference.rs` record that expiry pushes owned keys into `expired_keys`, and public embedded `tick()` does not drain that derived-state event queue. The state-only adapter explicitly consumes `take_expired_keys` through `for_each_shard` after tick and charges locks/destruction. It is permissible here only because no index, WATCH or notification consumer is configured. Forgetting this produces an unfair retained-memory result; discarding events is not general production advice.

## Redis 8.12.0 and Valkey 9.2.1

The tags were resolved through GitHub to exact commits:

| Engine | Source commit | Key TTL mechanism |
|---|---|---|
| Redis 8.12.0 | `215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2` | Separate `db->expires` key table; cursor scan with sample/bucket/time budgets; lazy observation on normal key access |
| Valkey 9.2.1 | `d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef` | Separate expiry kvstore; budgeted cursor scan and lazy checks; distinct key and hash-field jobs share active-expiry time budget |

Inspected primary sources: [Redis expire.c](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/expire.c), [Redis db.c](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/db.c), [Valkey expire.c](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/expire.c), [Valkey db.c](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/db.c).

Do not repeat the old generic claim that current Redis top-level key TTL is driven by a radix tree. The inspected key code calls `kvstoreScan(db->expires, ...)`. Redis `ebuckets` is relevant prior art for subkey expiry, but that is a separate mechanism.

Both inspected server lazy key checks use command-time wall-clock millisecond snapshots and `now > expire`, while Nazo/Kevy use `now >= deadline` at their monotonic finer-grained observation. The exact boundary is not identical. Use long-live phases and expired phases well outside the boundary for equivalent throughput controls, disclose millisecond precision, and keep equality-boundary conformance cases separate. Network RESP services additionally include transport/parser/command scheduling costs and cannot supply a pure data-structure ratio.

With expiration, server work may include DEL/UNLINK propagation to AOF/replicas. Async free, active-expire-effort, hz, persistence and replica configuration therefore belong in the source-bound test manifest. A manual Nazo all-due sweep and one budgeted server tick do different amounts of work; report completion fraction and total drain effort before comparing speed.

## Clock attribution

Rust documents UNIX Instant via CLOCK_MONOTONIC; Linux may satisfy clock_gettime through the vDSO. A source call to Instant::now is evidence of a clock read, not automatically evidence of a kernel crossing. Primary references: [Rust Instant](https://doc.rust-lang.org/std/time/struct.Instant.html), [Linux vDSO manual](https://man7.org/linux/man-pages/man7/vdso.7.html). Do not call the avoided work a syscall without verifying this binary/platform path. Raw clock-loop timings diagnose a component and must not be assigned directly to full engine speedups.

## Smallest useful experiment matrix

Separate deterministic integer-time component oracles from real-clock full engines. Keep full-key lookup, authoritative deadlines, identical final membership, payload ownership/reclamation and all timer maintenance costs in the full-engine measurements.

| Workload | Failure/cost exposed |
|---|---|
| Pure no-TTL hits/misses/updates and multi-key transactions | Clock/summary work accidentally paid by ordinary paths |
| Live TTL query + shortening/extension/cancellation | Current-state checks and mutation maintenance; no resurrection |
| One expiring entry in a large mostly immortal shard | Sparse discovery versus whole-table scan |
| A small TTL fraction spread across all shards | Cost hidden by a single affected-shard example |
| Repeatedly extend earliest before old deadline, then sweep | Early conservative-bound scan debt; stale heap event debt |
| Concentrated common deadline | Output work, destructor time, ordinary-operation stall and P99.9 |
| Long idle jump; maximum wheel horizon and just beyond | Empty-tick scanning and unsupported overflow |
| Cancel/delete/reinsert same identity | Stale-handle ABA and timer ownership |
| Read held past expiry while renewal/sweep waits | Borrow lifetime and post-lock time observation |
| Full lifecycle through final store Drop | Retained table capacity, deferred queue work, RSS/PSS |

For all controls record real work: records/buckets examined, timers allocated/live/stale, clock reads, exact removals, payload/destructor completions, CPU/wall per complete trace, requested/mapped bytes and process memory. Measure throughput in uninstrumented builds; allocation and clock counters are diagnostic separate binaries. Tail samples need sufficient completed operations, distinguish response latency from cleanup completion and report max plus event counts when bursts fall beyond P99.9. Retain adverse paired rounds. No timing result has been generated by this reviewer.

## Recommended scope to F

Preserve native inline ownership, existing exact record TTL and atomic per-shard summaries. First test lazy single observation-time capture for no-TTL transactions and no-finite-summary sweeps, plus metadata-only volatile TTL mutation if its semantics are added explicitly. There is currently no source justification for globally replacing the engine with a wheel, maintaining a global atomic on every operation, or weakening TTL read precision. Any per-record timer index must earn its extra handle/mutation/memory cost in the complete lifecycle, not solely sparse sweep time. Keep the mature wheel and indexed heap as strong controls and retain negative results rather than adding an unmeasured policy layer.

## Historical C1 review of the new durable path

Reviewed the parent's `src/durable.rs` together with `Store::change_expiration`, `Committer::append`, and `Journal::append_batch`. The reviewed durable source has SHA-256 `9dd8eb91a2ff6dbd866a5a4ba61ce16dc73333606c6b62bfc296a6856e10f63a`; subsequent source changes need an updated review binding. This reviewer authored only `tests/ttl_durable.rs` and this document, not the implementation.

**Accepted within the existing durability contract.** `set_expiration` checks journal health, resolves and validates the current live entry under its shard write lock, then serializes a complete Put borrowing the actual resident key and value. Journal append/group sync completes before changing the atomic summary and in-memory deadline; the write guard remains held throughout. The actual native V is not cloned, moved or reconstructed. The method checks health again before returning, including false paths. Encoding a past new deadline as Delete preserves the established no-older-incarnation-revival rule.

The full Put is deliberate. Recovery can discard a historical Put whose original deadline has elapsed and still recover the later complete renewal or cancellation. A TTL-only delta would need a different replay invariant and is not introduced here. Consequently durable deadline changes still serialize V and pay WAL bytes plus synchronization; the volatile no-value-work claim must not be assigned to the durable path.

The lazy encoding clock pair is created only by a finite `Put`. No-TTL Put, Delete and Keep do not need it. All finite changes in one transaction share the same pair. Wall/monotonic conversion and its existing non-atomic sample assumption remain unchanged. Serialization errors happen before journal append and memory publication, so they do not poison the store; real journal I/O failure still requires reopen. A deadline may pass while a callback/serializer/sync holds the lock, as with existing mutations: logical validity is checked at the protected observation and future reads recheck the resulting deadline. No promise of freshness at response delivery is added.

### New focused evidence

`cargo +1.100.0 test --offline --all-features --test ttl_durable` passes eight tests; one ignored test is a subprocess entry point that the ordinary crash test invokes. `cargo +1.100.0 clippy --offline --all-features --test ttl_durable -- -D warnings` passes. The parent's `durable::tests::untimed_encoding_needs_no_clock_pair_and_ttls_share_one` unit test was also run independently and passes. These are correctness checks, not timing runs.

- Non-Clone Native containing Vec and String preserves its own address and owned buffer addresses across renewal and cancellation; its original destructor runs exactly once on store Drop. Each successful live change emits a full Put and serializes the value.
- Renewal and cancellation reopen successfully after the original deadline has passed; a finite shortened deadline expires and does not reveal an older incarnation.
- Shortening directly to the past and overwriting with an expired new incarnation both recover as absent. A later fresh incarnation survives cleanup.
- Absent/expired changes return false with byte-identical WAL and no value serialization or premature Drop.
- Intentional serializer errors on renewal/cancellation leave the value, deadline, addresses and complete WAL unchanged; normal subsequent changes still succeed. A mixed no-TTL/TTL transaction encoding error publishes neither proposed change.
- A real filesystem checkpoint error poisons the journal; the new API rejects both present and absent keys before serialization and leaves the old WAL intact. This is health-gating coverage, not a newly injected append-write failure; the existing journal/committer tests cover failed writes and follower wakeups.
- A subprocess acknowledges successful renewal and cancellation, is killed without store Drop, and both changes recover. This is process-crash evidence on the host filesystem, not a physical power-loss validation.

The tests deliberately cover the distinct durability branches without introducing test hooks, alternate writers, TTL delta records or runtime dependencies into production code. No new durable correctness defect was identified in this review.

## Final C3 disposition

The historical lazy encoding-clock change above is not adopted. Final C3 restores every existing F7 source line, retaining only native/durable deadline mutation. Its exact source identity and final correctness gates are reviewed in [ADOPTION_REVIEW.md](ADOPTION_REVIEW.md) and section 9 of [NUMERICAL_AUDIT.md](audit/NUMERICAL_AUDIT.md). Earlier timing data has the separately disclosed [coordination limits](COORDINATION.md); source facts do not certify hardware-causal speedups.
