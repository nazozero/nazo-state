# Integration decisions and independent acceptance

## Sharded memory and byte persistence

The native Memory store mutates under the caller's shard lock. Linux embedded applications can enable `sharded-bytes` for single-key byte state with one WAL queue and disk worker per persistent shard. The byte store offers immediate overload rejection through `try_put` and caller backpressure through `put`. Both acknowledge memory admission. Callers requiring a shard fence use `flush_shard`; a database-wide recovery point requires the explicit checkpoint contract. Typed Write, typed Sync and the TCP service retain their established entry points. [API and durability contracts](../../crates/nazo-shard-persistence/README.md)

The parent production revision is `a71b8e24aa00e77483b4b4c892ed1c61488ed436`. Commits `57aad090bbd3a13ce1accbc47a033a2c6376ec4d` and `171f8b4d4e410f13515a8aae37c1a2f689689634` preserve the exact control and selected source trees. The selected tree includes the original batch drain and wake policy. The six-engine comparison records both the long hot-write improvement and the short-window, independent-key, read and service Sync deficits. [Measured results and reproduction archive](https://github.com/nazozero/nazo-state/tree/7c95e1dc26e11418ce96ece7479f8631940ad53b/research/shard-memory-adoption)

## #100 adopted on main · explicit byte recovery

The product owner accepted the scoped 24013 verdict. The runtime production baseline is [23bcde6fb73f3acfd0e667ebffc4a55e4dbeefe5](https://github.com/nazozero/nazo-state/commit/23bcde6fb73f3acfd0e667ebffc4a55e4dbeefe5). Its first parent is the previous main `1be418ac11b1df90e8291968b74f0a56ea16e70f` and its second parent is the reviewed head `01927d9fb8b19c7429d279bd29315111f87b5611`. The merge and candidate have the same Git tree, `4184be87c207e0bc1b85041a0f8a239d72a22a7a`. The [closure receipt](https://github.com/nazozero/nazo-state/pull/100#issuecomment-7366904383) identifies the subsequent documentation-only main tip and both main CI runs.

A 64-bit address space is required for all feature combinations. Embedded callers using the `fixed-clock` feature and `Vec<u8>` keys and values may select `open_bytes_with_shards_and_clock`. Generic openers still validate the complete frame's CRC before invoking user deserialization. The byte opener stages operations privately and applies them after frame validation. Linux Write, Sync and directory-only startup use the generic opener; Memory uses the native in-memory store. WAL, TTL, Checkpoint, publication and ACK contracts carry forward.

| Evidence | Scope accepted by the owner |
|---|---|
| 24008–24010 | The [original freeze](https://github.com/nazozero/nazo-state/tree/db7302996670c8537c43ecd1a79d849cbf2383b3/research/stream-recovery-freeze) names the measured source `e9531b91e65721b6353566b24a35a5e1d716a84c`. [V100-1](https://github.com/nazozero/nazo-state/tree/0f8f3e1d25ae16a3134e957ab052d875e22be417/research/v-24009) remains a valid i686 counterexample. The owner removed 32-bit platforms from the support contract. |
| 24010–24011 | [U's report and platform freeze](https://github.com/nazozero/nazo-state/tree/fead0e499d6968726c4178a46211d2a79c9187be/research/24011) preserve the original ELF identities and the 8,192 × 4 KiB hot-cache single-checkpoint results. Ordinary Write CPU/op had a paired median ratio of **1.0503840157** against the **1.05** limit. Adverse Sync rounds, small-frame peak growth, generic and Memory ordering reversals remain on record. The 64 KiB window is an input increment; a large individual value, staged transactions and live state still consume memory. |
| 24012–24013 | [Engineering receipts](https://github.com/nazozero/nazo-state/tree/3a7e40ef26e96920383d1b1962acb2bd05c25572/research/explicit-stream-integration) and the [formal verdict](https://github.com/nazozero/nazo-state/blob/11e05478588932c4735029b586e1bf24a6311a30/docs/audits/100-final-adoption/VERDICT.md) qualify the explicit embedded path. The original measured and final recovery probes share a linked text section but have distinct ELF identities. Full CLI/export and Kevy comparisons belong to historical combined builds. #99 and offline enumeration retain their separate status. |

G3 external-resource reconstruction, trusted wall-clock assumptions and cross-instance dependencies retain their prior limits. Native AArch64 execution, cold disk, device power loss, long-running stability, production RTO, comprehensive non-regression and competitive replacement remain unqualified. The #100 streaming-recovery project is closed at this engineering milestone. No version release accompanies it.

## 20801 follow-up candidate

This branch starts at `ce9613752e4dcde5eaca050302e612e53300a7e2`.
The original [Draft #76](https://github.com/nazozero/nazo-state/pull/76) and
its U/V release decision apply to that fixed SHA. This follow-up selects six
Rust files across the following two changes. Both Cargo lockfiles match the
parent byte for byte.

| Selected source | Behavior and evidence |
| --- | --- |
| [Service 0d1eb179](https://github.com/nazozero/nazo-state/commit/0d1eb1797eabfb53162427b5aeb8112b48b63e57) and [test 8622c556](https://github.com/nazozero/nazo-state/commit/8622c556e8aab5a47d66270866b0119ac9ea99e4) | Recognize the blank CRLF sent by Redis 8.12.0 and Valkey 9.2.1 CLI before the final ECHO in `--pipe` mode. Each separator consumes one of the 64 parse slots and produces no reply. RESP bulk contents, malformed frames, connection order and Sync failure suffix suppression keep their existing semantics. |
| [Core 4ed294ef](https://github.com/nazozero/nazo-state/commit/4ed294efbf535da721e2e5f7d038c04b1f92aa15) | Confirm durable health under the touched guards before admitting a user update or transaction. Recheck before serialization and after checkpoint acquires all shard locks. A later disjoint failure may overlap an admitted callback. A pre-publication error or serializer unwind releases the shard guards before destroying staged changes and the returned callback result. The public API, WAL encoding, commit protocol and recovery path are inherited from #76. |

**Generic Sync reopen for lawful exclusive objects remains blocked.** With a
real exclusive resource, an ordinary TTL renewal produces a second Put.
The replay decoder tries to construct another owner before replacing the first
and returns `InvalidData`. A subsequent Delete in the journal still encounters
that earlier duplicate. The one-Put and post-checkpoint fixtures reopened
successfully. The checkpoint observation applies only to its tested image.
This follow-up covers admission and destruction on the write path. The
experimental WAL records and explicit ownership API stay on their research branch.

On the combined release, the two official CLIs passed all four Memory/Sync
imports with three business replies, zero errors and final counter 12. The
parent had reached the same counter but reported failure in all four cases.
The Sync imports survived reopen. Separate stream, backpressure and
post-fdatasync EIO checks exercised the real server. In the native probe a
real checkpoint failure (EISDIR) was raised before releasing a paused caller.
Both write callbacks were suppressed. The WAL and recovered values matched
the pre-failure state. In a separate real fdatasync-success-then-EIO probe,
the unacknowledged third-key write survived reopen, while the resumed caller
added no journal bytes and ran no callback. See this branch's Draft PR for the binary identity
and CI runs.

The earlier C panels compare the individual candidates with `ce961375`. The
isolated parser used 1.67% more CPU per ordinary frame across six pairs. The
network panel includes an adverse individual GET throughput ratio of 0.937
and a GET P99.9 ratio of 1.113 in another pair. The repeated-option and
missing-key GETEX error-precedence differences remain in the compatibility
matrix. The earlier timings have not been attributed to this combined ELF.
[Checkpoint, complete pair data, source identities and reproduction commands](https://github.com/nazozero/nazo-state/issues/79#issuecomment-7319711593).

## Original ce961375 integration

The original production candidate combines the native engine at `af3f425` with the repaired Linux inline service at `fc14d56a`. The tables distinguish code selected for this build from prior evidence. Each experiment remains available on its original research branch. Numbers below retain their original source, executable, workload and environment.

The [integration receipt and reproduction commands](integration-evidence/README.md) identify the actual binaries checked in this round.

## Adopted behavior

| Source | Decision and reason |
| --- | --- |
| [af3f425](https://github.com/nazozero/nazo-state/commit/af3f425c13d345e168eddb91dec60ee53baee237) | Retain randomized hashing and full equality, native ownership and borrowed reads, sorted shard acquisition, staged finite-key transactions, in-place TTL, explicit sweep/shrink, original synced WAL and resident checkpoint. Keep the directory-open fix that resyncs canonical ancestors after a failed directory sync. |
| [46ddc7ba](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7303464165) | Incorporate the `f65cb176` error-path correction and its regression. When the publish hook returns an ordinary error, release the guards before synchronously destroying both rejected changes and the callback result. On success the commit still precedes publication. User serialization panic follows the existing unwind rules. |
| [fc14d56a](https://github.com/nazozero/nazo-state/commit/fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746) and [75ea8f0d](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7314769925) | Keep the inline reactor, Linux level-triggered epoll, bounded work, naturally coalesced replies, connection order, output backpressure and between-command Sync rotation. Keep all four service fixes: exact absolute deadlines via the fixed clock, one atomic EXISTS observation, reply-size checks before mutating a native oversized value, and isolated admission/resource failures. Existing peers can proceed during listener backoff. Invalid descriptor/programming failures remain fatal. The latter commit records the 11 follow-up admission controls. |
| [7c0a1e82 and 34b21e22](https://github.com/nazozero/nazo-state/blob/34b21e22ab81428acd158a8cb513801427c473c4/research/42-bounded-atomic-read/README.md) | Select the bounded runtime-key snapshot for multi-key EXISTS. Retain the ordinary read when all positions address the same key. The native operation accepts 0–64 positions, preserves order, duplicates and misses, borrows native values and obtains one expiry observation after all involved shard guards are acquired. The wire limit is 63 keys. Ordinary and statically declared native operations keep their existing entry points. The historical varying-arity service panel found 124 fewer monomorphizations and lower CPU, with adverse end-to-end tails in some cells. At 64 distinct keys the bounded deduplication can perform 2,016 equality comparisons. |
| [119000e5](https://github.com/nazozero/nazo-state/issues/51#issuecomment-7314487200) | Retain epoll and Sync rotation. The older `49d1cd59` one-hour fixed-workset Memory test completed 144 million requests at 40k/s with 64 active and 384 idle connections. This qualifies that build and workload only. A slow single sync still stalls the inline reactor. |

During this integration, two historical release executables returned negative TTL
and PTTL for a native-imported deadline whose remaining milliseconds exceed
`i64::MAX`. The service now rounds in the requested unit before checking the
signed RESP integer range. PTTL reports a range error for that deadline. TTL
returns the representable seconds. A real TCP test verifies the original value
and exact native deadline after reopen. This change is confined to reply
formatting. The WAL and native expiry behavior remain compatible.

## Candidates left in research

| Evidence | Decision and boundary |
| --- | --- |
| [c6fd3fb4](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7313965216), [d7277dd6](https://github.com/nazozero/nazo-state/issues/75#issuecomment-7314709572) | Exclude same-connection suffix admission in a shared durable decision. If a real sync succeeds and then reports EIO, a grouped journal can be byte-identical to acknowledged success. The existing first-MISCONF-close contract requires the unattempted suffix to be absent on reopen. The first unacknowledged command may be durable. The ordinary native group commit for independently admitted calls remains valid. |
| [7c6d99a1](https://github.com/nazozero/nazo-state/issues/75#issuecomment-7316019625) | Keep the `957598de` I/O lane and its nonblocking read feature on the research branch. With a held real fdatasync, cold progress rose from 0/32 to 30–32/32, but open-load service CPU/op ratios were 1.804 and 1.886. Fixed writers lost throughput at both sites. The general worker pool also remains outside the candidate. |
| [Native lifetime and transaction alternatives](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7303464165), [GETDEL lifecycle](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7305840393) | Keep synchronous native ownership transfer through final destruction. Exclude deferred frees, allocator/arena substitution and alternative two-key mapping/lazy-clock combination. The latter showed local wins and adverse open-load tails. No measured cost justifies replacing the default hash, lock or resident layout. |
| [TTL accounting](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7311691017), [placement controls](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7311740594) | Retain the current conservative expiry summary. Extra state eliminated a common-deadline empty scan, but 1 ns staggered deadlines left 125,606 inspections and high-rate renewals cost additional CPU on the independent runner. A placement control reduced conflicts between independent writers, without establishing a generic production API or hash change. |
| [Resident checkpoint](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7309118583), [generic recovery](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7313280179) | Keep the original file format, complete transaction frames, native replay order, all-shard resident checkpoint and synchronous ACK. Removing the temporary checkpoint operation table improved local CPU with mixed tail outcomes. A local image plus suffix can duplicate observable user Deserialize or hold resources in an impossible order. Historical versions, shadow/preallocated files and winner-only replay stay out. |
| [Earlier convergence](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7272952479), [finite-key decision](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7303464165) | Existing A2 asynchronous acknowledgement, P2 admission/fairness, S3/S4, historical static read prototypes, general caches, dispatcher specialization and lock replacements retain their research status. Their alternate guarantees or narrow results do not alter this default. |

## Scope and direct-replacement roadmap

| Status | Surface | Contract or next qualification |
| --- | --- | --- |
| Supported | Embedded API | Native generic key/value storage, ordinary and prepared reads, direct ownership transfer, atomic updates and declared-key transactions, bounded dynamic read snapshots, TTL, explicit reclamation. Native write transactions reject duplicate keys before their callback. Callbacks and user traits obey the [native contract](../milestones/native-semantics.md). |
| Supported | Linux loopback TCP, one database | Binary-safe RESP2 array-of-bulk requests, fragmented input and ordered pipelines. PING, ECHO, QUIT, SELECT 0 and CLIENT SETINFO LIB-NAME/LIB-VER. The latter accepts metadata without storing a client registry. |
| Supported | Strings and deadlines | GET, SET (NX/XX, GET, EX/PX/EXAT/PXAT, KEEPTTL), GETSET, GETDEL, GETEX, SETEX/PSETEX, STRLEN, single-key DEL, EXISTS, INCR/DECR/INCRBY/DECRBY, TTL/PTTL, PERSIST, EXPIRE/PEXPIRE/EXPIREAT/PEXPIREAT with supported condition flags. Scalar wire values are bytes. Native values may have any permitted Rust representation. |
| Supported | Storage and resource envelope | Memory or strong Sync. One writer per trusted state directory, trusted compatible schema, checked complete records, incomplete tail removal and explicit native checkpoint. Connection limit 1–512, 64 arguments including the command, bulk ≤64 MiB, frame ≤64 MiB + 64 KiB, at most 64 commands per turn. Pending output suspends connection input/execution. The output batch can exceed 32 KiB by one complete reply. Partial input and stalled output have a nominal 10 s timeout assessed during 50 ms maintenance. |
| Explicitly rejected | Fail-closed operations | MULTI/WATCH return an error, close, and suppress subsequent buffered commands. SELECT other than database 0 and unsupported CLIENT subcommands return errors. Oversized protocol inputs and unsupported syntax/commands are rejected. A native old value exceeding 64 MiB cannot be returned as a bulk reply. Operations that must return that value reject before mutation or WAL change. |
| Unimplemented | Commands, data and wire | MGET/MSET, multi-key DEL, SCAN, hashes/lists/sets/sorted sets/streams, Pub/Sub, scripting, network transactions, richer client discovery and RESP3 need explicit per-command contracts. Prioritize the client workload's commands, then test options, duplicates, types, errors, pipeline state and TTL against pinned Redis/Valkey and official Kevy Embedded where APIs match. |
| Unimplemented | Persistence and migration | Native WAL/checkpoint only. Redis RDB/AOF import/export, periodic/async ACK modes and remote administration/checkpointing need separate format, ordering, error and recovery contracts. Cross-engine migration should verify full values, TTLs, atomic boundaries and time to first correct reply. |
| Unimplemented | Resource control, security and HA | Dataset maxmemory/eviction, whole-process memory budgets, operational telemetry, ACL/AUTH, TLS/remote listeners, replication, failover and cluster routing are separate milestones. Qualify memory under churn and slow peers, tenant/credential boundaries and replication/ACK semantics before broadening the supported deployment. |
| Awaiting independent acceptance | Replacement and service qualification | New candidate U performance and V correctness/evidence review, long-running Memory and Sync stability on this SHA, supported-client differential coverage, crash/poison/reopen controls and filesystem/device qualification. Hardware power-loss durability requires device evidence. Embedded native semantics and the network protocol require separate verdicts. |

During one service lifetime deadlines use a fixed wall-to-monotonic mapping. Reopen samples wall time again. A backward wall step may make a previously swept value in an old unretired WAL Put visible again. A historical mapping error cannot be inverted. A directory lock and CRC protect the documented storage workflow but provide neither authentication nor hostile-input resource limits. The 250 µs Sync budget is tested between commands. A blocking command, sweep or fdatasync can delay every peer and the maintenance timer. Per-connection limits do not bound the KV dataset, allocator retention or kernel socket memory.

## Handoff after the source freeze

- **U** records source, Cargo.lock, compiler and release executable identities for the frozen build, then tests native and wire paths separately against the appropriate fixed comparison (`fc14d56a` service, `af3f425` native, official Kevy Embedded 7.0.0, Redis 8.12.0 and Valkey 9.2.1). Match semantics, offered load, completed work and total CPU allowance. Reuse the existing panel definitions and the specific adverse small-arity and Sync cases. A recovered historical receipt remains attributed to its original executable.
- Record throughput, CPU/op and RSS/PSS per process, peak and steady, P95/P99/P99.9 per role with denominators. For scheduled load retain offered, admitted, rejected, completed-before-cutoff and drained totals. Distinguish generator delay, client FIFO, TCP, reactor scheduling, command execution, storage sync and scheduled-to-completion. Leave an absent timestamp or hardware cause unknown. Count the cost of the client, server and generators, plus initialization, maintenance, drain and destruction in separately labelled lifecycle measurements.
- **V** checks borrowed and owned native lifetimes, ordinary error versus unwind, canonical lock order, duplicate semantics, one snapshot time, poison-before-callback, guard release, exact TTL and reopen behavior. Recheck per-connection command order, no premature ACK, faulted first command versus absent suffix after reopen, oversized native old values, admission pressure/peer isolation, and the memory-only dependency graph. Validate the new tree and release receipt independently.
- Apply [the preregistered thresholds](https://github.com/nazozero/nazo-state/blob/e4eec39fc7a26b50b28a7426cb71bdc536774bb4/acceptance/criteria.json) per workload and role: at least five independent processes per formal cell, pair repetitions before summarizing, retain adverse results, and require ≥100,000 observations for each reported P99.9. A paired median throughput <0.95×, CPU or RSS/PSS >1.05×, or any role-tail >1.10× requires regression review. The inherited cross-engine ACK-crash matrix checks full payloads of acknowledged writes across SIGKILL. Fault-injected EIO, clean reopen and physical power loss have distinct evidence requirements. F integration checks qualify the build for these independent reviews.
