# Kevy Embedded 7.0.0: complete-path source comparison

## Scope and source identity

This audit reads the actual dependency used by the seventh-round F controls. It
does not replace a benchmark with a source-level operation count, and it does
not claim that Nazo is faster. The accepted comparison surface is the public
`kevy_embedded::Store`, configured for memory-only operation, manual TTL
maintenance, the same declared shard count, no eviction, and features
`core,persist` with default features disabled. Compiling persistence support does
not enable an AOF when no persistence directory is configured.

- All examined `kevy-{embedded,store,map,bytes,hash}` packages are **7.0.0**.
- Their packaged `.cargo_vcs_info.json` files identify upstream commit
  **`e756b61f68c90f889757914eed4ebe608e1ea0dd`**.
- The registry source used for the audit is
  `/workspace/scratch/f24e11454917/toolchain/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`.
- The inherited dependency declaration is
  `research/42-baseline-round7/bench/Cargo.toml:12`; its lockfile fixes the package
  checksums. No dependency source was edited for this audit.
- The GitHub connector independently retrieved the pinned upstream
  [`ops.rs`](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs)
  read/write surface and
  [`store_inner.rs`](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_inner.rs)
  final destruction path. They match the inspected package text. Other references
  below are to the packaged source at that same VCS identity.
- Nazo source references describe the inherited F tree **`ac8f724`**, including
  the accepted rejected-candidate destruction change. This is the complete
  `src/store.rs` / `src/durable.rs` implementation, not an Inline/Local Seal model.

Line references below are 1-based and belong to these fixed sources. The prefix
`embedded/` denotes `crates/kevy-embedded/src/`; `store/`, `map/` and `bytes/`
denote the corresponding upstream crate source directories.

## 1. Public borrowed reads

| Work | Kevy public path | Nazo public path | Comparison implication |
|---|---|---|---|
| Borrow live bytes | `embedded/ops.rs:105-109`, `Store::get_with` | `src/store.rs:233` and `PreparedRead::read` implementation | Use ordinary `read` versus ordinary `get_with` for the main common bytes case. A prepared Nazo query is a distinct API contract. |
| Lock selection | `embedded/ops.rs:69-77` checks memory/eviction policy; default no-eviction reads take a shared lock | Existing `parking_lot::RwLock` shared read | Kevy is not unconditionally exclusive-locking GET. |
| Lock implementation | `embedded/store_glue.rs:15-21`, `std::sync::RwLock` | `parking_lot 0.13.0` | A performance difference does not identify the lock implementation as its sole cause. |
| Lookup | `store/string.rs:173-198`: map lookup, exact expiry check, value tag, callback | Cached hash lookup, expiry predicate, callback | Both callbacks execute while the shard guard is held. |
| Ownership | Hot `Str` / `ArcBulk` callback borrows storage; `Int` formats into a stack buffer | Callback borrows native `V` | The 64 B / 4 KiB non-numeric bytes case introduces neither a per-read Vec copy nor an Arc clone in Kevy. |

`Store::get` is an owned-copy API (`embedded/ops.rs:54-60`);
`get_shared_owned` may clone a bulk Arc or allocate an owned small value
(`embedded/ops.rs:86-92`, `store/string.rs:130-156`). Neither is a fair primary
control for Nazo's borrowed `read`. Using the allocating `get` and then claiming
that Kevy intrinsically copies every read would be incorrect.

The public `Store` contains shared Arc handles, but `rshard`/`wshard` borrow the
existing shard handle (`embedded/store.rs:403-415`). They do not clone an Arc on
every operation. Do not attribute per-operation reference-count traffic to this
container layout without an actual clone in the path.

With no TTL, `Entry::is_expired` returns false without reading a clock
(`store/entry.rs:101-112`). Manual maintenance uses fresh monotonic time for
TTL-bearing entries. The no-TTL ordinary-read case therefore cannot justify an
optimization whose alleged benefit is deleting a Kevy clock read on every GET.

## 2. Public writes and native destruction

The public SET path is particularly useful for investigating critical-section
length:

1. `embedded/ops.rs:31-36` checks writability and acquires the shard write guard.
2. It executes `value.to_vec()` **under that guard** and passes the owned Vec to
   `kevy_store::Store::set`.
3. `store/string_set.rs:33-42,63-70` selects integer, SmallBytes, or ArcBulk
   representation. For a non-numeric 64 B value, the Vec allocation is adopted
   by heap SmallBytes (`bytes/lib.rs:183-196`). For a value larger than 64 B, the
   Vec is converted to a boxed slice and wrapped in an Arc. Do not describe this
   larger-value path as a second complete payload byte copy; the code explicitly
   adopts the owned buffer where capacity permits.
4. Without eviction, `store/string_set.rs:95-105,165-212,221-269` uses a raw-entry
   **single-probe overwrite** path. It replaces the value and updates memory and
   TTL bookkeeping. New-key and expired-then-insert paths may probe again.
5. The displaced value reaches `maybe_offload_drop`. With no installed bio-drop
   channel, `store/bio_drop.rs:48-53` drops it synchronously, still inside the
   public embedded shard guard. The embedded implementation does not install a
   bio-drop sender; that channel is a runtime/server facility. The presence of
   the bio-drop source module does not make embedded SET destruction asynchronous.
6. `embedded/store_glue.rs:82-112` performs configured commit hooks, then eviction
   and demotion checks. In the chosen feature/configuration combination, most
   optional hooks are absent or inactive, but the public path remains intact.

Nazo accepts an owned `Vec<u8>` on its public insert path. The caller can copy the
common input slice before lock acquisition, and the returned replaced value can
be synchronously dropped after the operation has released the lock. A common
bytes benchmark must include both input creation and replaced-value destruction
inside its timed operation. Moving that work outside the measurement would
manufacture an advantage. Moving it outside the shard guard while retaining it
inside the measured operation is a real API/path distinction.

This gives a concrete hypothesis: under mixed reads and overwrites, the placement
of allocation and destruction can lengthen other threads' wait times. It does
not establish the magnitude of that effect. A value-size or controlled Drop
intervention must preserve work and completion semantics and then measure the
whole public operation. The existing seventh-round rejected-candidate change
already uses this principle without adding retirement queues or new modes.

Kevy stores Redis-style tagged values; it is not a generic owner of arbitrary
non-Clone Rust values. Nazo tests involving user-defined Drop, moving an owned
value out, or retaining a borrow cannot be asserted to have a direct Kevy
equivalent. Test these as Nazo correctness/lifecycle obligations, and keep their
performance observations separate from the common bytes comparison.

## 3. Shard routing is part of the execution path

Kevy routes a key with `KevyHash` (`embedded/shard.rs:39-44`), then its map hashes
the query again (`map/map_keyed.rs:306-315`; mutable raw probes use the same
borrowed-key hashing scheme). The single-shard configuration bypasses the first
hash. Nazo computes a hash, selects its shard and uses that same hash for the
table lookup; stored cached hashes also avoid re-hashing records during growth.

These are static work differences. Optimizer inlining, CPU dependencies and
actual cache residency still determine elapsed cost; counting two source hash
calls does not prove twice the hash latency.

The **same bytes and same shard count do not imply the same conflict graph**.
Kevy's hash and Nazo's chosen BuildHasher differ. Small hot sets can accidentally
land in fewer shards in one engine. A routing-sensitive comparison must either:

- record the actual key-to-shard occupancy for each implementation; or
- deliberately construct and label same-key, distinct-key/same-shard and
  distinct-shard conditions for both implementations.

A single-key hotspot necessarily shares one shard in both engines, while a
large uniform set gives a useful ordinary-path comparison. Neither one alone
isolates the cost of true key conflict from coarse shard conflict.

Shared lock reader admission and release update synchronization state. Static
source or disassembly can establish the presence of atomic read-modify-write
instructions. It cannot establish the measured amount of cache-line migration,
coherence traffic, NUMA traffic or a specific CPU-stall category without the
corresponding dynamic evidence. This guest's unavailable PMU must remain an
explicit attribution limit.

## 4. Transactions: common effect and distinct contracts

The public cross-shard atomic API is
`Store::atomic_all_shards` (`embedded/ops_atomic_all.rs:382-410`). It acquires
**every** shard's write lock in shard-index order and keeps them through the
callback and commit. Nazo declares its transaction keys first and locks only
the affected shards, also in a global order (`src/store.rs:405-439`).

Kevy performs each transaction write immediately under the held guards. It
retains rollback information so later callback reads see earlier writes and a
returned error can restore prior state:

- `snap` checks a `HashSet`, obtains the prior value/TTL, copies the key into the
  touched set, and copies it again into the undo vector
  (`embedded/ops_atomic_all.rs:66-75`).
- `clone_with_ttl` clones the stored Value (`store/keyspace.rs:117-130`). The
  representation matters: cloning heap SmallBytes copies its data; cloning
  ArcBulk clones its Arc. Do not call every undo capture a full bulk-payload copy.
- `set` performs a value copy and records a command frame
  (`embedded/ops_atomic_all.rs:84-90`). `log_arg` copies each command part into
  nested Vecs (`:77-79`). These undo/log containers are maintained even for a
  memory-only Store.
- A transaction `get` returns an owned Vec (`:94-100`), unlike ordinary
  `Store::get_with`. Readback may therefore add an allocation and byte copy.
- On success the group traverses the queued frames. On callback error the undo
  vector is replayed in reverse (`:399-409,449-461,467-495`).

Nazo's callback instead borrows the initial entries and returns staged changes;
it does not expose Kevy's arbitrary read-your-own-writes command session. This
allows direct ownership and no generic undo clone. The F candidate also reuses
transaction lookup positions until a structural mutation invalidates the
corresponding shard's positions (`src/store.rs:430-505`).

A fair common task is an atomic two-key replacement or transfer whose callback
first observes both old values, computes the two changes, then commits. Observe
both values under one transaction on the validation/read side as well. Report
this **common effect** and the public API costs. Do not generalize the result to
equivalent arbitrary transaction programming models or panic behavior.

Important non-substitutes:

- `mget_with` takes an individual write lock for each key in turn
  (`embedded/ops_p3.rs:78-94`). It is not an atomic pair snapshot.
- `mset` groups and commits by shard (`embedded/ops_p3.rs:25-48`); its own contract
  excludes cross-shard crash atomicity. It is not a substitute for the all-shard
  transaction when cross-shard visibility must be atomic.
- `Store::atomic` takes the shard-zero lock (`embedded/ops_atomic.rs:395-400`).
  The API documentation's same-shard condition is insufficient reason to route
  an arbitrary multi-shard key pair through it; prefer the explicit all-shard
  surface for the sharded common transaction experiment.
- `with` / `with_key` expose the underlying keyspace and do not automatically log
  mutations (`embedded/store.rs:290-309`). They are useful diagnostic seams but
  cannot replace the public logged mutation surface in a full engine claim.

## 5. Persistence equivalence has a real boundary

For Nazo, `DurableStore::transaction` encodes all declared changes into a single
checksummed, synced journal record before publishing the state
(`src/durable.rs:190-216`, `src/store.rs:448-453`).

Kevy's all-shard transaction opens and closes an AOF group for **each shard**
(`embedded/ops_atomic_all.rs:467-495`). It performs per-shard group fsyncs; there
is no cross-shard transaction record in this path. Finishing all those fsyncs
successfully is not a proof that a crash between them leaves the entire
cross-shard transaction all-or-nothing. The common in-memory visibility contract
does not imply an equivalent crash-recovery contract.

Ordinary public SET mutates the guarded keyspace before `commit_write` attempts
its log operation. The shard lock prevents ordinary outside access during that
call, but an I/O failure path must be audited separately; success-path timing
does not establish failure visibility or rollback equivalence.

Consequently, this round can compare memory-mode public point operations and
the explicitly bounded common transaction task. It must not label a Nazo versus
Kevy multi-shard `Always` fsync throughput number an equal-durability transaction
result without additional recovery semantics and crash tests.

## 6. TTL precision and maintenance

Use manual TTL maintenance for the shared exact-expiry point-operation contract.
In that mode `store/entry.rs:108-112` checks a fresh monotonic clock only for
entries carrying a deadline. Clock caching is an explicit store setting
(`store/store_admin.rs:58-79`); do not infer that enabling a background reaper
necessarily enabled this flag without inspecting the actual initialization.

TTL writes have extra public-path work in Kevy:
`embedded/ops_bonus.rs:41-48` constructs the owned payload, formats the TTL in
milliseconds, issues the SET commit, and constructs/commits the absolute deadline
frame. `embedded/store_glue.rs:118-123` allocates the reference list for that
deadline frame. Some frame-preparation work remains even when no AOF is open.
This is a measurable full-path hypothesis, not grounds to bypass the public
method in the primary comparison.

Nazo transactions take one `Instant::now()` after acquiring their guards and
evaluate all declared entries at that instant. Kevy transaction reads can take
fresh time separately per read. A no-TTL or safely distant-deadline transaction
workload avoids confusing this observation-time difference with a throughput
advantage. Exact expiry-boundary behavior needs its own stated contract.

For expiry tests, distinguish logical absence at read time from physical
reclamation. `dbsize` counts resident map entries (`store/keyspace.rs:290-295`),
including untouched expired entries. It is suitable for matching Nazo
`resident_len`, not for claiming that all remaining entries are live.

## 7. Final Store destruction is asynchronous in Kevy

This is distinct from the synchronous displaced-value Drop inside SET.

`embedded/store_inner.rs:222-267` stops and joins the reaper and flushes configured
AOFs. It then calls `free_entries_off_thread` (`:278-283`), which detaches every
shard's entries and spawns `kevy-embedded-free`. The returned JoinHandle is not
joined. Successful return from `drop(kevy_store)` therefore does **not** witness
completion of the detached entries' reclamation.

Do not report construct-to-`drop(Store)` wall/CPU time as the same synchronous
native lifecycle as Nazo. Useful measurement boundaries are:

1. Phase-only results, with the whole-process/lifecycle mismatch disclosed.
2. An explicit synchronous **payload** drain before final Drop, such as public `flushall`
   (`embedded/ops.rs:206-216`) or complete public deletion of all verified keys,
   followed by validation that no resident entries remain. This drain must be
   outside phase-only results but inside any reported payload-drain total. A
   common cleanup operation should be charged consistently to both engines.

The second option still does not prove complete table reclamation: the core
`flushall` explicitly retains its table allocation (`store/keyspace.rs:333-336`),
and deleting the last key also retains capacity. That empty table is later moved
to the unjoined free thread. If table reclamation is relevant to a diagnostic,
the public `for_each_shard` callback can synchronously drop `detach_entries()`
after validation/drain (`embedded/store.rs:333-335`,
`store/store_admin.rs:45-48`). This is an explicit cleanup intervention, not the
normal final-Drop contract, and the final empty-container thread still has no
public completion handle.

The second option changes the workload's cleanup contract and must be named.
Do not silently replace final destruction with an artificial optimized bypass,
and do not assume process exit waited for the detached free thread.

## 8. Measurement and adoption rules for this comparison

The most informative next evidence is a small set of whole-operation
interventions, not another general lock replacement:

- Ordinary uniform bytes operations and a single-key hotspot at fixed exact
  read/write ratios, with 1/4/8 workers where available.
- Value sizes that distinguish cheap synchronous destruction from real
  allocation/free work, with the same observable payload bytes and mutation
  outcome in both engines.
- Atomic pairs with zero unrelated work and with unrelated point operations, so
  the cost of all-shard locking is visible as a separate public-API distinction.
- Nazo-only paused-borrow and controlled-Drop probes that validate ownership,
  completion and unrelated-shard progress. They must not be scored as Kevy
  comparisons without an equivalent observable lifecycle.
- Per-role completion counts, P95/P99/P99.9, CPU time and voluntary/involuntary
  context-switch counts. A combined mix percentile can hide the slower role;
  context switches alone do not prove a particular lock slow path.

Large enough observation counts and sustained phases are required before using
P99.9 as stable evidence. Pinning guest CPUs does not prove physical CPU
exclusivity or NUMA topology. A closed-loop operation percentile is service time
under that offered concurrency, not an open-arrival queueing SLO.

Any proposed Nazo change must retain the complete Baseline functionality and
the accepted synchronous lock-external destruction contract. Static work
deletion is a candidate explanation. Adoption still requires full-path evidence
covering normal operations, hotspots, transactions and native lifecycle, with
unfavorable results retained.

## Harness source review

The initial `harness/src/main.rs` was reviewed before its smoke tests. The common
bytes path uses `get_with`, public `set`, a borrowed target buffer, and an
operation-scoped Nazo `to_vec` plus synchronous old-value Drop. Both implementations
validate each key's complete final payload and then delete every resident key
before final Store Drop. This is appropriate for the declared idempotent SET
effect and synchronous payload-drain boundary, subject to the empty-table
reclamation limitation above. Because writes repeatedly use a key-specific
target value, final-state validation does not independently prove that every
transient overwrite was observable.

The source auditor reported two necessary corrections to the harness author:

- Kevy 7.0.0 `del` accepts `&[&[u8]]` and returns a removed count, not a single
  byte key and boolean. A one-key cleanup must assert a count of one.
- The native `disjoint` workload constructs keys grouped by actual Nazo shard
  hash. The initial bytes `disjoint` workload merely selected disjoint key-index
  ranges. It must be prohibited, relabeled as key-disjoint, or supplemented with
  actual per-engine routing evidence before claiming shard isolation.

Both corrections were subsequently verified in the concrete harness: one-key
deletion asserts a removed count of one, and bytes-mode `disjoint` is rejected.
The revised NativeCase/ByteCase borrow their key/initial/target fixtures, so the
timed final `drop(case)` does not also destroy those caller buffers. The bytes
fixture memory remains included in process RSS/PSS observations; those numbers
are not engine-only memory. The output also records a `cleanup_scope` warning
for Kevy's synchronous payload drain with potentially outstanding empty-table
and background cleanup. The source review accepts the common bytes operation
path with these explicitly retained limits.

No eighth-round performance measurements were run by this source auditor. The
report's static findings should be cited with the final source identity and
actual harness configuration, not treated as measured performance results.
