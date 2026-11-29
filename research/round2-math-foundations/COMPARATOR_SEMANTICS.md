# Comparator semantics audit — frozen 2026-11-29

## Scope and result

Read-only audit of official releases, documentation, and implementation at the commits below. No build, benchmark, fault injection, or competitor modification was performed. No other Nazo round-two branch or candidate was read. Code-derived counterexamples below are deductions from the inspected paths, not experimentally reproduced failures.

A comparable byte-key/value subset exists. Full Nazo semantics are **not automatically shared** by either comparator. In particular, Kevy has a borrowed read API; its multi-shard in-memory isolation does not supply one cross-shard durable commit decision; and Valkey transactions do not roll back execution errors. These distinctions must be settled before a speed ratio can support an equal-semantics claim.

## 1. Immutable identities and build boundary

| Component | Frozen version and commit | Provenance / build requirement |
|---|---|---|
| Nazo baseline | `306d40af3cbf2fa591ddc7735064078ce2000903` | The team's already audited baseline, recorded in `FIRST_ROUND.md`; this task did not re-audit its implementation. Candidate, baseline, Rust clients and Rust adapters must all use Rust 1.100.0 / Edition 2024. |
| Valkey | **9.2.1**, `d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef` | Official latest release API published **2026-11-26 06:15:51 UTC**; release prose labels it November 25. Lightweight tag points directly to this commit. Valkey is native C: freeze its actual C compiler, linker, libc, allocator, flags and dependencies separately; do not describe it as built with Rust 1.100.0. [V-release] |
| Kevy Embedded | **7.0.0**, `c9ab549dad6970f1ab4816b97e5ef306cb5aef16` | Official latest release published **2026-10-01 02:20:31 UTC**. Annotated tag object `a53f29867e7adffa65638c5c6dec68d8f1ff581c` peels to that commit. Workspace declares Edition 2024, minimum Rust 1.97.0, and an unpinned `stable` toolchain. Override explicitly to **+1.100.0**; compatibility is not build-verified here. [K-release, K-build] |

The previously verified local compiler is `rustc 1.100.0 (0ef1bc386 2026-11-09)`, full commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5, x86_64-unknown-linux-gnu. Re-record `rustc -Vv`, Cargo, lockfiles, dependency hashes, features and binary hashes with the actual experiment.

Kevy's release profile uses opt-level 3, fat LTO, one codegen unit, panic=abort, strip=true. Cargo dependency profiles are controlled by the benchmark workspace, so importing the crate does **not** automatically reproduce that profile. Declare the common Rust profile and allocator choice explicitly. Kevy's default features include persist, indexes, text/vector, replication/listener, tiering and streams/geo; pin a minimal supported feature selection for the common workload and record all exclusions. [K-build]

## 2. Reads, ownership and clocks

**Borrowed reads.** `Store::get` returns `Option<Vec<u8>>`, but `Store::get_with` accepts an `FnOnce(Option<&[u8]>)` and executes it while holding the shard guard. For hot string/bulk values the lower layer lends resident bytes; integer strings are formatted on a stack buffer, and cold values require a read/materialization. `get_shared_owned` additionally clones an Arc for bulk values; small values allocate. Comparing only Kevy's copying `get` against Nazo's borrowed callback would select an unnecessarily expensive interface. For borrowing comparisons use `get_with`, matching the work performed inside the callback and its lifetime. Returning a borrow beyond that callback is a separate contract. [K-read]

Kevy's read-lock choice depends on eviction/tiering policy: the ordinary no-budget configuration permits shared reads; policies that need access tracking or cold promotion may require exclusive access. Pin maxmemory, eviction and tiering. The `get_with` path itself is non-mutating. Valkey's normal client API returns a protocol reply, not a Rust reference into its server. Compare it on a byte-output service contract, charging transport and decoding, or explicitly call the result a deployment-level comparison. [K-read]

**Runtime expiration.**

| Engine | Inspected behavior | Consequence |
|---|---|---|
| Kevy Embedded | Native deadlines are monotonic nanoseconds from an `Instant` anchor; expired iff `deadline <= now`. The embedded keyspace does not enable cached time, so a TTL read obtains fresh time; a no-TTL read avoids the clock. | A manual/background reaper setting changes reclamation scheduling, not the rule that an expired GET is absent. |
| Valkey 9.2.1 | Deadlines use wall-clock milliseconds and command-time snapshots. Ordinary lazy lookup's `timestampIsExpired` tests **now > deadline**. Setting an already due absolute expiry separately tests **deadline <= command time**. | Exact boundary behavior differs from the monotonic inclusive predicate; forward/backward wall-clock changes are also not the same model. |

Kevy converts between monotonic deadlines and absolute Unix milliseconds when recording/restoring TTLs. This introduces millisecond quantization and restart/wall-clock semantics that must be part of the contract; it does not make runtime TTLs continuously follow wall time. Valkey documents both access-triggered and background expiry. [K-clock, V-clock]

A no-TTL or entirely live/entirely expired workload away from the boundary can compare a declared common subset. It does not establish equivalence at exact deadlines, during clock jumps, or after restart. Exact TTL equivalence requires a proven adapter with clock conversion, lookup checks, metadata and maintenance costs included. Do not silently drop these cases from a whole-engine claim.

## 3. Transactions, callbacks and durable visibility

**Declared footprint and one callback.** The team's baseline audit records duplicate-key rejection, ordered locking of declared shards, one callback invocation, and publication under the whole footprint. Kevy `atomic` and `atomic_all_shards` also invoke an `FnOnce` body once, with no retry loop in the inspected implementations. The former calls `self.lock()`, which locks shard **0**; despite prose saying keys must share a shard, it does not route to an arbitrary chosen shard. Use a one-shard store for this API in the common suite. The latter locks **every** shard in index order and routes keys; this preserves concurrent isolation at the cost of global exclusion. Its public signature takes no declared key list. Duplicate-key validation or declared-access enforcement, if required, belongs in a measured adapter. Transaction `get` returns owned bytes even though the standalone API has borrowing. [K-txn]

Kevy returns closure `Err` through an undo path. This is not a general proof of unchanged TTL state:

- First touch snapshots the value and **remaining whole milliseconds** via `clone_with_ttl`.
- Rollback calls `put_with_ttl`, which sets a fresh deadline `now + saved_remaining_ms`.
- Therefore, touch a live TTL key, perform callback work lasting beyond its original deadline, then return `Err`: rollback can restore it with a future deadline. More generally, elapsed callback time extends the saved deadline, less the rounding loss.

This is a direct source-derived counterexample to *absolute deadline-preserving abort*. No runtime reproduction was attempted. Do not infer panic rollback either: the body is not wrapped in a rollback guard/catch in these paths. [K-txn, K-clock]

**Valkey.** MULTI/EXEC isolates queued commands from other clients, but execution-time errors do not roll back successful sibling commands. WATCH may abort and require client retry; retrying arbitrary application callbacks is not once-only execution. Lua scripts accept declared key arguments and execute atomically with respect to other clients, so a fixed byte-level read/modify/write operation can be implemented there. This is not generic native Rust `FnOnce`, arbitrary captured ownership, or a general rollback facility. Native modules or a transactional adapter change the system being compared and must be frozen and costed. [V-txn, V-script]

**Successful synchronous writes.** With persistence configured, Kevy mutates under a write guard, appends, then releases the guard. `AppendFsync::Always` in the inspected direct embedded path flushes and calls `sync_data` before successful return, so ordinary competing shard readers cannot observe the change before that success. Stage/mapped modes are disabled for Always; a queued/offloaded AOF mode would require its own audit. `EverySec`, `No`, or a later `fsync_aof` barrier must not substitute for this visibility contract. [K-durable]

There are two material limits:

1. **AOF error after mutation.** In `set`, the value is already changed when `commit_write(...)?` can return an I/O error; this path has no rollback or failure poison. The write gate checks shutdown/replica status, and reads are still available. Thus a failed append/sync can leave an observable value. In `atomic`, closure-error undo does not cover a later `commit_group` error. A fail-stop/rollback adapter and its recovery rules are needed to match a stronger baseline failure contract.
2. **Cross-shard crash atomicity.** `atomic_all_shards` calls begin-group on individual AOFs, appends per-shard records, then ends and syncs each group sequentially. Its markers contain no shared transaction decision. Crash after shard A's commit/sync but before shard B's commit marker permits A's transaction to replay while B's incomplete group is discarded. Holding all RAM locks does not close this crash window. This is a source-derived trace, not a measured failure. Even in one shard, the marker/replay proof and fault cases need validation; `begin_group` records marker-write success with `.is_ok()` rather than returning the error, and old V1 logs omit markers. [K-durable, K-txn]

Valkey's `appendonly yes`, `appendfsync always` path flushes/syncs AOF before ordinary pending client replies; `beforeSleep` orders the AOF flush before client writes. On Always write/fsync failure the inspected AOF code exits instead of acknowledging buffered replies. Pin `no-appendfsync-on-rewrite no`; the opposite setting bypasses the intended fsync during rewrite. This supports the external response boundary, not a claim that server RAM is physically untouched before sync. Full failure/recovery equivalence still needs tests. `WAITAOF` confirms a prior write prefix after those writes are already visible; it is not an interchangeable sync-before-publication operation. [V-durable, V-wait]

Kevy's README persistence table still describes possible loss of a reaper tick on process kill, while v7 release/config/source introduce a shared staging ring for EverySec/No. Preserve this documentation disagreement; neither README throughput percentages nor process-kill survival establish power-loss durability. [K-release, K-durable]

## 4. Eligible common workloads and adapter accounting

| Workload | Valid comparison lane | Required limit |
|---|---|---|
| Byte GET, no TTL, hot data | Nazo/Kevy direct borrowed callbacks; separate owned-result lane | Same bytes inspected/copied, same hit mix and value distribution; no claims about arbitrary generic V from a byte-only result. |
| SET/delete, no persistence | Direct embedded lane; separately identical RESP service lanes for all engines | Same allocation/ownership boundary, return values and concurrency. Charge server facade, network, client and deserialization in the service lane. |
| Fixed multi-key operation, successful executions | Nazo declared transaction; Kevy one-shard atomic or all-shards atomic; standalone Valkey prevalidated commands/script | Match actual results and isolation; count all locks, undo clones, protocol work and callbacks. Do not infer rollback/crash/failure equivalence. |
| Synchronous durable single-shard operation | Explicit Always modes, fixed initial log format, successful sync and replay checks | Match acknowledgment, visibility and failure semantics; default EverySec is ineligible. |
| Full declared multi-key, exact TTL, failure-safe durable publication | **No automatic common lane established** | Prove and validate an adapter first; unsupported is not zero cost and not a competitor throughput result. |

Charge key hashing/preparation, deduplication, serialization, copies, Arc operations, undo records, expiry checks, lock acquisition, commit framing, fsync/group waiting, recovery metadata and maintenance. Prepared-key costs may be amortized only with the same documented reuse distribution. Reclamation debt, log growth, reaping and compaction must appear in a sustained workload or in a separately charged lifecycle total. Pin transaction size, shard mapping, contention, pipeline depth, group-commit policy and concurrency; otherwise a batching change can masquerade as an algorithm improvement.

## 5. Formal hardware eligibility

These are experiment prerequisites derived from the user's explicit isolation requirement, not measurements performed here.

- Reserve actual hardware capacity: exclusive physical cores including SMT siblings (or disable SMT), fixed NUMA placement, and an exclusively controlled memory/storage contention domain. CPU affinity/cpuset alone is insufficient evidence on a shared, oversubscribed host.
- Account for **all** worker, reaper, AOF, server-I/O and client threads. Isolate load generators from the measured core budget or include their cost symmetrically; declare both server-only and end-to-end boundaries where useful.
- Freeze CPU/microcode, kernel, governor/turbo policy, memory channels/size, allocator, huge-page and NUMA policies. Record thermal/frequency/steal-time evidence and run order, not only nominal core count.
- For durability, use the same identified device/filesystem/mount/cache policy with known flush behavior, sufficient free space, and exclusive I/O. A tmpfs or page-cache-only run cannot establish durable performance. Separate process-kill, OS crash and power-loss models.
- Preserve source/binary/config hashes, seeds, operation traces or reconstructible generators, raw timings/counters, repetitions and paired randomized run order. Validate outputs and error counts outside the timed region without hiding mandatory runtime work.

Without both an eligible host and a semantically accepted candidate/adapter, run only functional/proof experiments. No formal Baseline/Valkey/Kevy performance conclusion follows from this audit.

## Primary source register

All accessed 2026-11-29. GitHub files were read through the official repository connector at immutable commits. Line numbers identify inspected functions, not a separate version.

- **[V-release]** https://github.com/valkey-io/valkey/releases/tag/9.2.1 ; API `/repos/valkey-io/valkey/releases/latest` and `/git/ref/tags/9.2.1`. Search citation refs: `turn481264972view2`, `turn494863530view2`.
- **[K-release]** https://github.com/goliajp/kevy/releases/tag/v7.0.0 ; API `/repos/goliajp/kevy/releases/latest`, `/git/ref/tags/v7.0.0`, `/git/tags/a53f29867e7adffa65638c5c6dec68d8f1ff581c`. Web renderer failed; connector returned release/tag metadata successfully.
- **[K-build]** https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/Cargo.toml (106–108,174–179); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/rust-toolchain.toml ; https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/Cargo.toml (features).
- **[K-read]** https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/ops.rs (31–110); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-store/src/string.rs (130–198,276–).
- **[K-clock]** https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-store/src/clock.rs (26–60); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-store/src/entry.rs (94–112); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-store/src/keyspace.rs (42–84,117–144,258–264); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/shard.rs (`fresh_keyspace`); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-verbs/src/aof.rs (51–59).
- **[K-txn]** https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/ops_atomic.rs (395–418,rollback,commit_group); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/ops_atomic_all.rs (382–410,449–495); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/store.rs (20–31,295–309,418–421).
- **[K-durable]** https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/store_glue.rs (`commit_write`); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/shard_restore.rs (177–201); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-persist/src/aof.rs (333–379); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-persist/src/aof_txn.rs (19–139); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-persist/src/replay_txn.rs ; https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/config.rs (237–258); https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/README.md (transaction/durability tables).
- **[V-clock]** https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/expire.c (682,975–981); https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/db.c (2189–2248); https://valkey.io/commands/expire/ (`turn730821993view2`).
- **[V-txn]** https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/multi.c (313–429); https://valkey.io/topics/transactions/ (`turn730821993view0`).
- **[V-script]** https://valkey.io/topics/eval-intro/ (`turn547735899view0`).
- **[V-durable]** https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/aof.c (1290–1405); https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c (1949–2096); https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/valkey.conf (1745–1768); https://valkey.io/topics/persistence/ (`turn730821993view1`, `turn494863530view0`).
- **[V-wait]** https://valkey.io/commands/waitaof/ (`turn974839905view0`).

Next concrete action: before implementing any comparator adapter, select a candidate's exact contract and classify each row above as native support, proved adapter, or unsupported. On an eligible host, first reproduce the listed failure traces and deadline boundary cases for the frozen binaries; only then benchmark the accepted common lane.

