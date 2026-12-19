# Redis command compatibility

Nazo-State implements Redis-style commands and RESP2/RESP3 on its native storage
engine. Redis 8.12.0 is the behavior reference for supported commands. It is not
a specification for Nazo-State's storage layout, persistence files, allocator or
execution model. A command whose contract conflicts with the native architecture
is explicitly unsupported; it must not silently acquire different guarantees.

## Scripting is outside this build

The TCP and embedded command APIs omit `EVAL`, `EVALSHA`, `FCALL`, their
`_RO` forms, `SCRIPT`, and `FUNCTION`, including in all-feature builds.
They are absent from command discovery and cannot run inside `EXEC`.
The Lua timeout settings are unavailable. No interpreter is linked.

RDB import rejects function records before publishing any data.
The time-series cluster client still sends a read-only query to remote peers
using `EVAL_RO`. That path requires a peer with scripting support.

## Memory observations and admission

`used_memory_peak`, `MEMORY STATS`'s `peak.allocated` and Rust `MemoryUsage::peak_bytes`
report the highest observed store allocation. A transient increase between
usage queries can go unrecorded. These figures do not measure process RSS or PSS.
With `maxmemory` enabled, admission checks current published ownership even
when no one queries statistics. An admitted command can cross the limit;
already admitted concurrent commands can do so together. The policy applies
at the next check. This is not a hard process memory ceiling.

## Native persistence is authoritative

See [TCP WAL policies](../operations/reliability.md#loopback-service) for native write and sync guarantees. Redis AOF files,
manifests and a leftover `dump.rdb` cannot replace that recovered native state.
An independent RDB snapshot or replication wire codec does not change the native
recovery authority.

`NZSYNC` confirms a native completed prefix. `NZCHECKPOINT` performs the native
checkpoint. These operations retain their native errors, ordering and durability
guarantees. A Redis command or optional network feature
cannot disable native logging or weaken a successful Sync acknowledgement.

| Redis-specific capability | Nazo-State boundary |
| --- | --- |
| Redis AOF files, manifests, replay and rewrite | Unsupported; no second persistence log or startup replay |
| `CONFIG SET appendonly yes` and AOF-specific runtime settings | Explicitly rejected |
| `CONFIG GET appendonly` / `CONFIG SET appendonly no` | Reports native WAL enablement / accepted only when already disabled. INFO aof_enabled stays 0 because Redis AOF is unavailable. |
| `BGREWRITEAOF` | Explicitly unsupported; use the native checkpoint when that is the intended operation |
| `BACKUP` | Redis AOF backup protocol is explicitly unsupported |
| `WAITAOF` | Explicitly unsupported; native prefix confirmation is not Redis AOF sequence/FACK compatibility |
| `WAIT` | Tracks the supported replication acknowledgement contract; it does not imply Redis AOF persistence |

Native Write/Sync still apply when a TCP or embedded command mutates the store.
`INFO` reporting AOF disabled is compatible with native persistence being enabled:
they describe different mechanisms.

## Atomic slot migration

`CLUSTER MIGRATION` and the internal `CLUSTER SYNCSLOTS` protocol are explicitly
unsupported, including migration status and cancellation. Valid requests return
an error rather than an empty status list, a task identifier or a successful
handshake. Classic `MIGRATE` and `CLUSTER SETSLOT` remain in the supported scope.

The paused ASM receiver prototype retained the entire import in a private memory
store, copied complete afterimages, and paused the whole service while scanning
the destination keyspace and publishing a single native transaction. Its total
staging/spool budget and cutover pause were not bounded by the current native
memory and publication contract. That prototype is not part of the implementation.
This is a current architectural boundary, not a claim that the wire protocol is
impossible to implement. Supporting it must preserve native recovery and resource
guarantees without introducing a second persistence engine or an unreviewed
storage publication model.

## Cluster membership and diagnostics

`CLUSTER RESET` and `CLUSTER FORGET` are unsupported. Removing a node
from the slot table would leave existing peer sessions free to restore its
old membership. Replica reset also needs a coordinated change to replication
and stored data. `CLUSTER LINKS` is unsupported because the native bus does
not maintain Redis per-link event masks or send-buffer counters. All three
return explicit errors. The boundary tests check keyspace, slot ownership
and persistence separately from Redis compatibility counts.

`CLUSTER BUMPEPOCH` and `CLUSTER FLUSHSLOTS` use the existing topology
publication path. Clearing slots requires an empty local database and
does not delete any keys. The Sync checks include reopening the same
configuration and WAL after a successful EXEC.

## Validation and declared limits

The command inventory is a reference inventory, not a claim that every discovered
Redis capability is implemented. The validation tools distinguish:

- **Verified behavior:** the precise commands, options and modes exercised against
  the reference, including their return types and state changes.
- **Intentional incompatibility:** an explicit architectural boundary such as the
  AOF capabilities above, checked for a clear rejection and absence of side effects.
- **Known differences:** a supported scope still differs in a recorded observation.
- **Uncovered behavior:** no sufficient behavior test has been performed.

An intentionally unsupported command is not counted as a successful Redis
differential observation. Its result is reported separately. Native recovery,
transaction, replication and fault checks remain required. Existing Redis AOF
experiments are historical evidence, not an implementation or release gate.

Equivalent command results do not require matching Redis's internal object
encoding, tree layout, allocator accounting or unspecified ordering. Stable
semantic differences remain visible; reference nondeterminism is recorded rather
than hidden by sorting replies or discarding candidates.

## Cluster Search catalog

`FT.CREATE`, `FT.ALTER`, `FT.DROPINDEX`/`FT.DROP`, aliases and synonyms propagate
to the serving primaries through authenticated server requests. Each shard uses
the ordinary native catalog and WAL. A partial failure can leave successful
shards committed, matching the observed reference behavior; this is not a new
cross-shard transaction or a shared physical index. Admission checks command
permission and the complete index prefix domain at the originating node.

The [catalog fixture](../../tools/redis_compat/search_cluster_catalog.py) covers
three primaries, RESP2/3, Memory/Write/Sync modes, independent native WAL reopen,
and a real Redis replica with `WAIT` on the original connection. The
[timeout fixture](../../tools/redis_compat/search_cluster_catalog_timeout.py)
keeps that connection's known local commit position even when a remote shard
has not completed. Nazo-State bounds coordination by a five-second service
deadline; the tested Redis reference instead waits for the delayed shard.
That completion difference is explicit. A timeout does not roll back an
already committed shard.

## Cluster Search queries

The [three-primary fixture](../../tools/redis_compat/search_cluster_query.py)
compares ordinary `FT.SEARCH` against two independent Redis clusters. It
covers per-shard scores, global sorting and pagination, local tie cutoffs,
count modes, hash and JSON projections, aliases, permissions, and errors in
RESP2/3. Shards select and load their own candidates. The coordinator merges
typed sort keys and complete rows, then applies the requested page. The
per-shard frame limits, cumulative wire budget and service deadline can reject
large or slow requests. The wire budget is not a peak memory bound.

These results do not cover distributed vector queries, aggregation, cursors,
hybrid queries, profiling, replica ingress, or CPU timeout parity.

## Spatial and non-finite vector observations

The recorded GEOSHAPE checks cover [438 RDB/replication observations](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7572331649)
and [1,936 indexing-state observations](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7572391396),
including first-error handling and missing fields. These are scoped results, not
complete geometry compatibility. The [native geometry implementation](../../crates/nazo-state/src/native/search/geometry/README.md)
uses conservative spatial bounds and deterministic empty geometry. Redis
Query Engine [records a spherical R-tree envelope rounding issue](https://github.com/RediSearch/RediSearch/blob/v8.12.1/src/geometry/rtree.cpp#L259-L265)
that can make removal depend on tree layout; reproducing that layout or its
allocator accounting is not part of the native contract.

Previously retained mixed finite/NaN/infinity receipts
(`vector-flat-nonfinite-list-candidate.jsonl` versus `vector-flat-nonfinite-ref2.jsonl`,
and the corresponding `vector-hnsw-...` files) show **343/1,224 FLAT** and
**442/1,224 HNSW** reference observations changing across independent Redis
processes, despite stable repeats within each process. This establishes observed
nondeterminism, not its cause or a blanket exemption for non-finite inputs.
The [vector evidence fixture](../../tools/redis_compat/search_vector_nonfinite_order.py)
records two independent references, raw candidate replies, within-process repeats
and cross-process differences. Only the sign of a NaN distance is normalized;
hit identities, order, cardinality and RESP types remain compared. Stable
candidate differences remain reported, and reference-only collection cannot
count as a candidate pass. Its small `--scope finite` FLAT controls use distinct,
finite squared-L2 distances; broader approximate-search behavior remains outside
what those controls establish.

## Command documentation

Nazo-State supplies its own wording for `COMMAND DOCS` and `HELP`. Use the
structured command names, arguments, flags and version fields for discovery.
The compatibility suite keeps both raw replies and compares the ordered
syntax, field types and history versions separately from descriptive text.
For search settings, names and values still have to match.
