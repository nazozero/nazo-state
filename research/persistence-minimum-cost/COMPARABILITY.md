# Persistence contracts and comparison boundaries

Source audit and Linux correctness probes, 2026-11-30 (Asia/Shanghai).
An `always` setting is a starting point, not proof that complete persistence
contracts are equivalent. In particular, successful acknowledgement durability,
observed-state durability, transaction recovery and namespace replacement must
be evaluated separately.

## Fixed sources

| Engine | Version / source commit | Audited implementation |
|---|---|---|
| Kevy Embedded | crates.io `7.0.0`; `e756b61f68c90f889757914eed4ebe608e1ea0dd` | Published `core,persist` dependency, checked against the commit recorded by `.cargo_vcs_info.json` |
| Redis | `8.12.0`; `215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2` | Existing local `redis-server --version` confirms `v=8.12.0 sha=215f2e33:0`; GitHub tag resolves to the same commit |
| Valkey | `9.2.1`; `d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef` | Existing local binary reports `v=9.2.1`; source is the cached release tree, tag resolved through GitHub |
| Nazo | Baseline and this branch's selected candidate | `src/durable.rs`, `src/commit.rs`, `src/journal.rs`; benchmark report must record exact candidate and baseline SHAs |

These are fixed controls, not a claim that each is the latest release.

## Necessary contract

For each externally observable successful write, the recovery evidence must
already have passed the promised stable-storage barrier. A complete transaction
must recover wholly or not at all, including when its caller never receives a
reply. An incomplete operation can be present after recovery; a partial atomic
transaction cannot. A failed sync leaves its durable outcome uncertain and must
not permit unverified state to become a successful read.

A single successful `fdatasync` can cover several complete transactions in an
ordered log prefix. Hence one barrier per transaction is not a lower bound:
the necessary condition is coverage by a successful barrier before publication.
Batching must retain individual transaction boundaries and errors. The barrier
cannot be removed merely because bytes reached a userspace buffer, `write`
returned, or a process-kill test happened to recover them.

On Linux, `fdatasync` also persists metadata necessary to retrieve the data,
including file size. It does not establish durability of newly created or
renamed directory entries. Filesystem namespace changes require the relevant
directory syncs. See the primary [Linux fsync manual](https://man7.org/linux/man-pages/man2/fsync.2.html).

## Matrix

| Dimension | Nazo synchronous store | Kevy 7.0.0 `Always` | Redis 8.12.0 / Valkey 9.2.1 AOF `always` |
|---|---|---|---|
| Successful single-key mutation | Complete framed log reaches sync before new state is published | Mutate under shard write lock, append/flush/sync before releasing lock and returning | Execute in memory, append/flush/sync before client replies are sent |
| Observing a new value on the normal successful path | Read is ordered after durable publication | Shard lock prevents concurrent readers until successful sync returns | Both write replies and read replies are held until AOF synchronization; this is stronger than merely delaying the writer's `OK` |
| Append/sync error | Journal/store failure state prevents successful later reads/writes until reopen | Error is returned, but already changed state becomes readable; reproduced with `EIO` | `always` append/sync error exits the process, preventing pending reads/writes from being acknowledged |
| Payload corruption that preserves valid command/type syntax | CRC32 covers each complete transaction payload; a checksum mismatch rejects open even when typed decoding would succeed | New V2 files have CRC32C per command record; mismatches are detected. Default `ReplayMode::Strict` stops at the damage and open quarantines/truncates the suffix; this differs from Nazo refusing open. Legacy V1 has no record CRC | The ordinary incremental AOF for these SET workloads is RESP without a per-command checksum; a changed value of the same encoded length can remain syntactically valid and be replayed. RDB-base checksums do not cover later incremental commands |
| Multiple keys, one recovery unit | One checksummed transaction frame in one WAL | Single-shard `atomic` has BEGIN/COMMIT and one sync; multi-shard `atomic_all_shards` has independent log commits and can recover partially | This benchmark uses one `MSET` command for two blind writes, encoded/replayed as one command. `MULTI`/`EXEC` is a separate valid transaction mechanism, with incomplete-transaction recovery governed by policy |
| Runtime transaction error rollback | Defined by Nazo transaction API; failure state must remain enforced | Closure `Err` restores touched state; persistent commit errors are a distinct path and do not gain that rollback | Redis-style transactions do not generally roll back already executed commands after a runtime command error |
| Group synchronization | Concurrent callers can share a sync while retaining transaction frames | Embedded individual `set` calls normally sync individually; `atomic` groups its mutations; reactor batching is a different API/path | AOF output for multiple commands/client requests can share one write and one sync per event-loop batch |
| Fresh file / replacement namespace | WAL open and checkpoint paths explicitly synchronize directories | Audited AOF create and rename paths synchronize file contents but do not explicitly synchronize parent directories | AOF manifest/file lifecycle has separate durability steps; do not infer all of these merely from the `always` knob |
| Snapshot / log compaction | Full-store checkpoint and atomic replacement of journal image | Frozen per-shard view + diff log + snapshot/log identity; shards saved independently | Background child snapshot/rewrite plus AOF lifecycle; extra memory, CPU and I/O must be counted |

This matrix is source-backed except where a probe is explicitly identified.
It is not a claim of exhaustive crash verification for any reference engine.

### Shared fault model, distinct integrity contracts

The common comparison scope is successful synchronous acknowledgement and
all-or-nothing recovery of the selected valid single-key/two-key operations,
assuming the operating system/device honors the successful sync and stable bytes
are not later silently changed. Cross-shard Kevy transactions and its uncertain
I/O visibility behavior remain excluded as described above. Torn/incomplete
tails require the explicitly reported recovery policy; rejecting a damaged log
and automatically repairing it are different availability outcomes.

This is **not** full equivalence of typed-schema validation, arbitrary byte/bit
corruption detection, corruption-repair policy, or all file-lifecycle guarantees.
Nazo retains its frame CRC, strict complete-frame corruption rejection and typed
decoding in both baseline and candidate. The benchmark does not remove them to
match an external engine's ordinary AOF format. Conversely, the lack of a
per-command checksum in a Redis/Valkey incremental SET log is a specific format
difference, not a general ranking of those engines' durability in every aspect.
CRC protection itself has finite collision properties and is not authentication.

The fixed Redis/Valkey `catAppendOnlyGenericCommand` functions write RESP array
and bulk-string lengths plus argument bytes. Their `loadSingleAppendOnlyFile`
paths parse and execute those commands without validating a separate checksum
for each one. Therefore a syntax-valid SET value change has no expected checksum
to compare against in that stream. Their RDB-base load paths call `rdbLoadRio`,
whose checksum validation is separate and configuration/format dependent (Valkey
also has streaming-compression codec checksums). A checksummed base does not
retroactively protect subsequent incremental AOF records. This finding is a
source audit; no additional corruption experiment was performed here.

## Configurations eligible for comparison

For **successful single-key writes to already established data files**, use:

* Nazo synchronous `DurableStore`.
* Kevy `Config::default().with_persist(dir).with_appendfsync(AppendFsync::Always)`.
  Choose and disclose the shard count. For workloads without expiration, manual
  maintenance is sufficient; expiration benchmarks must include required upkeep.
* Redis/Valkey `appendonly yes`, `appendfsync always`,
  `no-appendfsync-on-rewrite no`, `save ""`, `maxmemory 0`.

For **two-key all-or-nothing writes**, the actual `tx2` benchmark uses one Nazo
transaction, Kevy `with_shards(1)` plus `Store::atomic`, and one Redis/Valkey
`MSET` command. These are two blind replacements with one atomic recovery unit,
not a general read-modify-write application callback. Prevalidated `MULTI`/`EXEC`
can support other equivalent operation sets, but it is not the RESP operation
measured by this matrix. Do not use multi-shard Kevy durable transactions as an
equivalent recovery control. The command implementations are
[Redis `msetGenericCommand`](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/t_string.c)
and [Valkey `msetGenericCommand`](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/t_string.c).

All measured calls must return success. Validate every key and all value bytes
after the run, and again after reopening the same data. Also keep deliberate
process-crash acknowledgement/recovery tests separate from clean reopen tests.
If either comparison requires Nazo's failed-I/O visibility semantics, unmodified
Kevy 7.0.0 is **not equivalent** and cannot be called a fully equal guarantee
control. Its successful-path numbers can still diagnose execution costs if
clearly labelled with this limit.

For established-file steady-state measurements, explicitly synchronize the
created data directory after initialization and outside the timed window, or
state that crash survival of initial namespace creation is outside the measured
scope. An external setup sync does not repair later library snapshot/rename
semantics. Retain Nazo's production directory syncs.

`auto-aof-rewrite-percentage 0` may be used for a bounded append-only experiment
to keep unrequested background rewrites out of that measurement. It must be
reported as an append-only phase, followed by separate compaction/snapshot work
if the conclusion concerns total lifecycle cost. Disabling rewrite does not
remove the per-write synchronization obligation, but it does defer maintenance.

EverySec, `appendfsync no`, no-AOF mode, `WAITAOF` with unverified timeout/result,
snapshot-only operation, and a client batch that is not atomic are not substitutes
for these contracts. Networked Redis/Valkey numbers include RESP/network/client
work; compare both service CPU and total client+service CPU rather than describing
the difference as a pure storage-engine gain.

## Probe evidence

The [minimal probe](kevy-audit/README.md) uses the unmodified published Kevy
dependency. Injecting an AOF `fdatasync` error makes `set` return `Err`, followed
by a successful read of the changed value. Exiting immediately **after a real
successful sync** of the first log in a two-shard 128-key transaction recovers
59 changed keys and 69 old keys. The one-shard `atomic` control recovers all 128
changed keys at its corresponding post-sync boundary. See
[retained results](kevy-audit/results.json).

No physical power failure, VM reset or kernel crash was performed. A process
crash preserves the operating system's page cache; these results establish the
reported process-crash and error-path counterexamples, not device power-loss
behavior or a complete durability proof. The probe does not exercise new-file
directory entries or snapshot rename crash boundaries.

## Primary source map

Kevy exact-commit sources:

* [Single-key set/get and shard lock scope](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs),
  [commit_write](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_glue.rs).
* [AOF append/open and Always flush/sync](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof.rs),
  [transaction markers and group sync](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof_txn.rs).
* [Single-shard atomic](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops_atomic.rs),
  [cross-shard commit_group_all](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops_atomic_all.rs).
* [Borrowed-piece encoding and CRC](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/record_pieces.rs):
  source bytes feed the encoder directly; there is already no owned intermediate
  RESP frame on the normal append path. Do not propose removing a nonexistent
  copy. Framing/CRC still traverse the relevant pieces.
* [V2 record CRC32C envelope](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/record.rs),
  [checksum verification during replay](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/replay_walk.rs),
  [default Strict quarantine/truncation policy](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/modes.rs).
* [Snapshot capture and per-shard save](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_persist.rs),
  [snapshot/log commit](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/snapshot_commit.rs),
  [rewrite replacement](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof_rewrite.rs).

Redis and Valkey exact-commit sources:

* Redis [beforeSleep reply ordering](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/server.c),
  [AOF Always sync and fatal I/O error behavior](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/aof.c).
* Valkey [beforeSleep reply ordering](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c),
  [AOF Always sync and fatal I/O error behavior](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/aof.c).
* The same AOF source files contain `catAppendOnlyGenericCommand` and
  `loadSingleAppendOnlyFile`: plain incremental command encoding/replay.
  [Redis RDB checksum load/write](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/rdb.c)
  and [Valkey RDB checksum/streaming-compression handling](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/rdb.c)
  show the separate base-image integrity checks.
* [Redis persistence documentation](https://redis.io/docs/latest/operate/oss_and_stack/management/persistence/),
  [Redis transactions documentation](https://redis.io/docs/latest/develop/using-commands/transactions/),
  [Valkey persistence documentation](https://valkey.io/docs/topics/persistence/).

The server sources explicitly describe the always-policy promise in terms of
acknowledged **or observed** writes and exit on fatal AOF I/O failure. Their
documented batching is compatible with that promise; batching itself does not
weaken durability.

## Vectored-I/O implementation boundary

POSIX's minimum supported vector count is not the kernel's allocation-free
threshold. In upstream Linux v6.18,
[`UIO_FASTIOV` is 8](https://github.com/torvalds/linux/blob/v6.18/include/uapi/linux/uio.h),
[`vfs_writev` supplies an eight-entry stack array](https://github.com/torvalds/linux/blob/v6.18/fs/read_write.c),
and [`iovec_from_user` allocates when the vector count exceeds that array](https://github.com/torvalds/linux/blob/v6.18/lib/iov_iter.c).
Thus eight header/payload pairs (16 vectors) avoid a userspace vector allocation
but can add an in-kernel allocation. Four pairs (8 vectors) stay within that
upstream fast path. This is an implementation cost to compare, not proof that
four pairs outperform eight; fewer syscalls may outweigh the allocation. The
workspace runs a vendor Linux 6.18.57 kernel whose exact build source was not
available, so the upstream path is an informed diagnostic rather than a PMU or
kernel-allocation measurement of this guest.

[`writev` may return a short successful write](https://man7.org/linux/man-pages/man2/readv.2.html).
Its noninterleaving guarantee is not power-loss atomicity and does not replace
per-transaction framing or synchronization. Rust
[`IoSlice::advance_slices`](https://doc.rust-lang.org/std/io/struct.IoSlice.html)
supports advancing past exactly the reported prefix. Rust `File` vectored-I/O
support varies by platform; a portable `Write` API does not itself promise one
native gather syscall everywhere.
