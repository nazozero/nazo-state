# Redis command compatibility

Nazo-State implements Redis-style commands and RESP2/RESP3 on its native storage
engine. Redis 8.12.0 is the behavior reference for supported commands. It is not
a specification for Nazo-State's storage layout, persistence files, allocator or
execution model. A command whose contract conflicts with the native architecture
is explicitly unsupported; it must not silently acquire different guarantees.

## Optional Lua scripting

Default builds do not link an interpreter or expose scripting in command discovery.
An explicit server build with `--features lua` enables EVAL/EVALSHA,
their read-only variants, SCRIPT management, FUNCTION libraries and FCALL.
The same command service is available through TCP and embedded command
sessions; the native Rust storage API does not need a Lua runtime. It uses the
pure-Rust omniLua interpreter in Lua 5.1 mode. Redis 8.12.0 vendors Lua
5.1.5; the compatibility target is that release's observable scripting
behavior, not reuse of its C implementation or ABI. The differential
`tools/redis_compat/lua_boundary.py` checks the current boundary against a
pinned Redis server in RESP2 and RESP3, in each native persistence mode.
Script-level `redis.setresp` is independent of the client's negotiated RESP
version. The scripting API implements the status/error and SHA1-hex helpers.
The guest environment is restricted rather than a general-purpose Lua
process. Lua 5.1 `load` (a reader function) and `loadstring` accept in-memory
text only, at most 32 KiB per chunk and 1,024 reader calls, sharing the
invocation's 256 KiB string-work budget. `string.dump` is bounded and may
serialize a Lua function, but binary loading is rejected even for a
VM-generated chunk, matching the Redis 8.12 text-only parser boundary.
Coroutines share the VM's instruction/memory budget and inherit its existing
cancellation and debugger callback before any resume, including through
`coroutine.wrap`. The standard `os.clock` returns process CPU time using
the same platform accounting as diagnostics; other OS/file/package access
is not exposed. Like Redis, the guest excludes `getfenv`, `setfenv`,
`newproxy` and `print`. Redis's patched VM-only read-only-table flag is
not provided by omniLua; CJSON's array-marker table remains mutable. These
boundaries distinguish language compatibility from native data commands.
The bounded Lua 5.1 table subset includes `insert`, `remove`, `concat`,
`getn`, `maxn`, `sort`, `foreach`, `foreachi` and the obsolete `setn` error.
Insert preserves Lua 5.1 sparse indices; shifts and scans are limited to 4,096
entries per call. Sort and concat accept up to 512 entries and share the
invocation's 256 KiB string work budget. Sort comparisons and traversal
callbacks execute inside the metered Lua VM.

Lua 5.1 `string.find`, `string.match` and `string.gmatch` accept binary strings
and support patterns and captures. They share the invocation's string work
budget. Needles are limited to 128 bytes; subjects are limited to 16 KiB for
literal search and 512 bytes for pattern search. Pattern matching retains the
VM matcher instruction budget. Each `string.gmatch` iterator advances past an
empty match using the Lua 5.1 rule and ignores extra arguments. `string.gsub`
supports Lua 5.1 replacement templates, functions and tables. Templates are
limited to 1 KiB. The 64 KiB substitution limit includes retained source
bytes; template expansion is bounded up front, and replacement callbacks are
charged before the native matcher can copy their result.

The Lua 5.1 `bit` library uses signed 32-bit results during EVAL and function execution, not
FUNCTION LOAD; numeric strings are capped at 128 bytes and variadic folds at 128
operands to bound native work.
`string.rep` supports Lua 5.1 call and method forms, including binary strings,
with cumulative input/output copying limited to 256 KiB per script or function
invocation. Counts are signed 32-bit and the Lua 5.1 third
argument is ignored. Other excluded native string operations remain outside
this subset.

`cjson.encode`, `cjson.decode`, `cjson.null` and `cjson.new` cover the bounded standard-JSON
subset in EVAL and function execution. Null is distinct from Lua nil; default
array shape and 14-digit number output follow the tested Redis behavior.
New module tables are independent and share the same null identity and invocation
budget; at most 64 new tables can be constructed per invocation.
Each invocation has a cumulative 256 KiB conversion budget (counting input, structural
rescans and output) and 8,192 nodes, with at most 32 levels of nesting. The
decoder uses the same bounded UTF-8 JSON parser, with an opt-in/out numeric
extension compatible with the tested Lua CJSON behavior. The `encode_number_precision` option
applies 1–14 significant digits; EVAL shares one setting and function calls
share another. SYNC/ASYNC flush resets only the corresponding family, and
new module instances start at 14.

`cjson.encode_sparse_array` uses the same configuration lifetimes as number
precision. It can convert sparse arrays into objects, reject them, or adjust
the ratio and threshold. Disabling the sparsity check keeps the hard node and
byte limits in effect. `cjson.encode_max_depth` and `cjson.decode_max_depth`
configure container depth separately. Their Redis-style setting defaults to
1,000; the effective maximum is the smaller of the setting and the server’s
32-container hard limit. `cjson.encode_invalid_numbers` defaults to rejecting
non-finite numbers. Explicitly selecting `true` emits Redis’s `inf`, `-inf`
and `nan` tokens; `"null"` emits JSON null. `decode_invalid_numbers`
defaults to true and accepts the tested CJSON numeric extensions (NaN,
infinity, hexadecimal, plus/leading zero). Hexadecimal conversion uses the
same Lua VM numeric parser with an explicit work bound. The flag does not
relax structural JSON validation. `decode_array_with_array_mt` preserves
array identity, including empty arrays, via the Lua CJSON metatable
marker. Each decoded array gets its own marker. Redis makes that marker
read-only; the current Rust VM does not expose a read-only table primitive,
so guest code can mutate it. This specific metatable behavior is not
Redis-compatible. `encode_keep_buffer` controls a single bounded reusable scratch
buffer shared by module instances; disabling it releases retained storage.
Configuration follows the already established EVAL/Function/new-module
lifetimes.

`cmsgpack.pack`, `unpack`, `unpack_one` and `unpack_limit` support the
Redis Lua wire subset during EVAL and function execution. Lua strings use
the Redis raw/string markers, including binary strings, and cursor variants
return a zero-based offset or -1 at end. There is a separate cumulative
256 KiB / 8,192-node budget per invocation and a 32-level decode limit.
Packing a table at nesting level 16 writes nil, as in Redis. This is not
a general MessagePack extension-type decoder.

Lua 5.1 `struct.pack`, `struct.unpack`, and `struct.size` support native and
explicit byte order, alignment, fixed and length-prefixed binary strings,
and floating-point fields. Standard script byte and result bounds apply.
Lua `math.random` uses Redis's deterministic non-cryptographic sequence.
Scripts and functions on one instance share that sequence; clearing the
script cache does not reset it.

Lua 5.1 `string.format` is available as a function and a string method.
Decimal width and precision use Redis's two-digit limit; binary strings
and unsigned negative arguments follow the Redis formatting rules.
Formatting is charged to the existing per-call string budget.

`redis.log` and the four `LOG_*` levels are available during EVAL,
library registration and function calls. Notice and warning are sent to a
bounded background logger; debug and verbose are suppressed by default.
Lines are bounded and dropped when the queue cannot keep up. Logging
does not participate in datastore transactions.

Plain `#!lua` script headers are parsed without changing script digests or
source line numbering. `no-writes` and `no-cluster` are enforced in
direct and queued execution. The allow-oom, allow-stale and
allow-cross-slot-keys policies are described below; unknown flags are
rejected.

### Command execution and resource boundaries

A nested script command resolves the ordinary command metadata and key specs,
then uses the existing transaction planner. The invocation supplies its
declared keys, read-only state, current ACL, cancellation and native work
budget. It does not have a second argument parser or a second data store.
Native replies are projected directly to Lua values (including RESP2 and
RESP3 null, status/error tags, maps, sets, scores, stream replies and module
results). The TCP and embedded command paths retain their native reply
encoding; neither must pass through a Lua VM to execute an ordinary command.

Covered command families include:

- Strings, conditional and counted edits, multi-key reads/writes, numeric
  operations, range reads and edits; key metadata, expiration, scan and
  random-key selection; eviction protection (BLESS GET/SET/CLEAR and
  SCAN over declared rows); DUMP/RESTORE, COPY, MOVE and RENAME. Cross-database
  transfers use the existing scoped transaction, declare their logical keys
  and propagate the actual database-qualified mutations. Cluster routing
  restrictions remain authoritative.
- Hashes (including field expiration and field scans), lists and non-waiting
  blocking-list forms, sets (including expiry, algebra and random selection),
  sorted sets (including ranges, set operations and blocking pops), bitmaps,
  HyperLogLog, geospatial commands, arrays, streams and consumer groups.
- Enabled optional data modules: JSON reads and edits, including bounded
  JSON.DEBUG MEMORY with this engine's native storage-size estimate; vector membership,
  search and links, probabilistic Bloom/Cuckoo/Count-Min/Top-K/t-digest,
  time-series samples, ranges, rules and queries, search documents,
  search/aggregate/hybrid queries, cursors, suggestions, spelling/dictionaries,
  synonyms, aliases and bounded schema operations. Legacy document operations
  share the same native hash and index paths.

This is a description of the shared capability, not a claim that every
combination of command options is equivalent to Redis. A command that
would wait inside the atomic scope cannot suspend the script waiting for
another client to change that same scope. Module commands are available
only when their own feature is enabled. Dynamic data dependencies (for
example time-series compaction targets and SORT BY/GET keys) must also be
declared. BLESS SCAN does not authorize access to undeclared key metadata;
  ordinary SCAN can enumerate names without authorizing subsequent reads.
  An index-wide DD deletion validates every actual document key
before any deletion publishes. Internal migration commands such as
RESTORE-ASKING, global destructive administrative operations, connection
control and Redis-specific persistence mechanisms are outside the ordinary
script data contract. FT.INFO now shares its native index-statistics
projection with ordinary clients. A script accounts for the actual traversal
of the bounded index snapshot, and directly projects the diagnostic's
structured reply to Lua, including inside FCALL and scoped EXEC. Nazo-State
reports its own synchronous indexing state and memory statistics; these
need not match Redis's asynchronous indexing counters or allocation sizes.
FT.PROFILE SEARCH, AGGREGATE and HYBRID compose their native bounded
query result with the same diagnostic projection for EVAL, FCALL and scoped
EXEC, without an internal RESP round trip. Decorated FT.SEARCH and its
profile share the native row/field projection with the wire path, including
scores and explanations, sort keys, payloads and structured FORMAT EXPAND
values. Ordinary searches do not allocate a script projection page.
Trace timing and native execution phase labels describe this engine rather
than simulating Redis internals.
Lua and registered functions inherit the existing maxmemory admission
result at the enclosing command or EXEC boundary. Older scripts reject a
memory-growing command under pressure before their first write, while a
declared writable script or function requires the explicit allow-oom flag
to start over the configured limit. Read-only scripts can still compute
and query. This does not disable native script work, value, transaction
or durability limits.
Function source catalogs participate in the same replication publication
coverage as ordinary committed rows. A catalog update overlapping the
first replica's snapshot is represented by the protected committed source
bundle, not silently lost. A functions-only RDB filter transfers that
catalog independently of application data.
The allow-stale script/function flag admits computation on a disconnected
read-only replica, while each nested command still uses the native stale
admission metadata; it cannot read stale dataset keys. Legacy EVAL on a
connected read-only replica may perform reads and computation but cannot
publish a data mutation. The allow-cross-slot-keys flag is recognized in
source and function metadata, but cannot waive the declared-key transaction
contract: dynamically accessed undeclared keys are rejected, and explicit
cross-slot key declarations still route as CROSSSLOT. This is deliberately
not Redis's permission to introduce local undeclared keys across slots.

The script-only native work bounds include a 1 MiB value limit,
16,384 collection work items and a 128-item structured reply budget.
The search diagnostic projection allows up to 128 children per aggregate and bounds
the total typed events by the same collection-work limit and the reply-frame
budget. It does not change the default limits for other operations.
Commands that would exceed their actual work or resulting value budget
reject the command before publishing its edits. Ordinary TCP and embedded
data commands do not use these script budgets. Queries requiring an index
refresh within the staged script currently bound actual traversal of the
private store view; an index query on a larger view can be rejected even
when its returned page is small. This is a resource boundary of the current
scoped snapshot, not a permanent data model limit. Successful earlier script
commands remain committed if a later command returns a script error.

Expiration conditions use the ordinary parser. SET qualifies NX, XX, GET,
KEEPTTL and EX, PX, EXAT or PXAT. Every key must be declared, including all
keys in multi-key commands; non-key arguments are not declarations. Commands
also have to pass their normal ACLs. MGET preserves request order and
duplicates; missing or non-string values become RESP2 false or RESP3 nil inside
Lua. The reply budget includes each repeated value and its framing before
serialization.
Scripts and functions can use `redis.acl_check_cmd` to check their caller's
command, key and channel permissions without executing anything or recording an
ACL denial. Invalid command names, subcommands and argument counts raise an
error. The check shares the command and argument-byte budgets with `redis.call`
and `redis.pcall`; an allowed result does not override scripting admission,
declared-key boundaries or read-only mode.

The bridge uses the existing bounded command transaction path. A Lua error preserves a
successful write prefix; a failed storage commit is not acknowledged.
Declaring a large key alone does not read or copy its value. Unused keys,
metadata reads and bounded slices of large values retain their lazy path;
a command that needs an over-budget whole value or would produce an
over-budget edit returns a script error without closing the connection.
In search-enabled builds, indexed document edits use the existing index-aware write scope.
Successful edits and their index updates publish together, even when a later
Lua command returns an error. Bounded native search queries observe the
same scoped document/index state during the invocation.
EVAL, EVAL_RO, EVALSHA, EVALSHA_RO, FCALL and FCALL_RO may queue in scoped-key MULTI/EXEC.
They share the queued transaction's atomic write scope and database selection.
Script-level errors occupy one EXEC reply and preserve completed staged writes;
a failed storage commit publishes none. SCRIPT EXISTS can also be queued and reads
the cache when its EXEC element runs, without refreshing recency. Standalone
servers also allow SCRIPT LOAD and SCRIPT FLUSH [SYNC|ASYNC] in both EXEC scopes.
Subsequent commands in that transaction see the staged cache and JSON settings;
other connections see the new cache only after the store commits. WATCH aborts
and storage failures discard the staged changes. Other SCRIPT controls cannot
be queued. Index-aware EXEC scopes can run the EVAL and FCALL families on
indexed documents, including an index created by an earlier EXEC element.
A queued script cannot use another EXEC element's key declarations to read an
implicit data dependency. The transaction planner selects the shared staged
scope before executing EVAL or FCALL; it does not run scripts on the narrower
resident member-delta overlay. Function admission happens before acquiring storage locks; a queued call uses the caller authorized for
that EXEC element. Standalone EVAL, EVALSHA and their read-only variants
can run on a replication primary. A bounded group of committed afterimages
is propagated as one transaction; replicas do not evaluate the Lua source.
Redis's deprecated EVAL-only `redis.replicate_commands()` reports success
without changing that behavior or the native WAL policy. Redistribution
controls such as `redis.set_repl` are not implemented: silently suppressing
WAL or replica propagation would change the native durability/failover
contract. There is no AOF or WAITAOF compatibility layer.
Scripts that exceed the replication batch limit are rejected before their
data changes publish. Replicas also admit client EVAL_RO and EVALSHA_RO
outside MULTI under their normal ACL and stale-read policy; allow-stale
allows computation, not access to stale data keys. The local Lua cache is not sourced
from the replication stream. On a standalone primary, EVAL and its
variants can also be queued in a replicated EXEC on byte rows. Each
script's afterimages appear at its position among other queued commands.
Such transactions must fit the pending replication backlog. If the
batch cannot be retained whole, none of its storage edits commit.
Direct client EVAL and EVALSHA, including their read-only forms, also
run in cluster mode after routing admits all declared keys. The Lua
host still rejects access to undeclared keys. The EVAL family can also
queue on a cluster connection; EXEC must pass aggregate slot and migration
routing before the staged scripts run. Routed FCALL and FCALL_RO use the same
key routing and EXEC checks. FUNCTION libraries are node-local catalog
objects: an application that uses several cluster primaries must load each
target primary. Routed EVAL and FCALL, including queued calls, may update
indexed documents through the same local staged index scope when Search is
enabled. Writable scripts on replicas remain unsupported.
The three-primary Redis comparison lives in
`tools/redis_compat/lua_cluster_routing.py` (Redis server, Redis CLI,
Nazo-State server).
`SCRIPT KILL` and `FUNCTION KILL` can interrupt a running call through a
separately serviced connection before the first admitted write. The host
uses the existing VM instruction hook; cancellation does not expose Lua's
debug library or lift script budgets. Calls that have started writing
reject cancellation and keep their committed prefix. `SCRIPT DEBUG NO`
keeps interactive debugging disabled. YES and SYNC start an interactive
session on the next EVAL over standalone plaintext loopback TCP without
replication. The bounded debugger supports stepping, breakpoints, source
listing and local scalar inspection without exposing Lua's debug library.
YES keeps staged writes private and discards them; SYNC applies its prefix
through the ordinary commit path. Console `eval` and `redis` execute in
the same bounded script context, with the existing command ACL, declared
keys and staged writes. Console `trace` reads up to 32 live call
frames without enabling guest debug APIs. Lua timeout configuration
remains unsupported. The
script cache is in-memory; it is not replicated or persisted. Up to 500 scripts
first seen through EVAL/EVAL_RO survive by execution recency; SCRIPT EXISTS
does not refresh them. First admission by SCRIPT LOAD instead uses a separate
128-entry budget and is never subject to EVAL eviction (unlike Redis, this
budget is finite). Loading an already cached EVAL script does not pin it.
FLUSH removes entries from the active cache before replying. The default is
SYNC; ASYNC normally reclaims the detached cache on a background thread,
falling back to bounded inline reclamation if the single queue slot is busy.
Already admitted evaluations can retain their source.
Cross-node TimeSeries access from a local atomic script is not qualified;
local time-series commands share the same native rules and dependency checks.

Standalone Memory, Write and Sync support `FUNCTION LOAD [REPLACE]`, `FUNCTION DUMP`,
`RESTORE [APPEND|REPLACE|FLUSH]`, `DELETE`, `FLUSH [SYNC|ASYNC]`,
`LIST [LIBRARYNAME pattern] [WITHCODE]`, `FCALL` and `FCALL_RO`.
Lua registration accepts positional or named arguments. The named form
supports descriptions, `no-cluster` (deny invocation in a cluster), and
`no-writes`: only functions registered with the latter
can be called by `FCALL_RO`, and neither call form allows such a function
to write. Function names are case-insensitive; library names retain case.
`FUNCTION HELP` lists the available subcommands. `FUNCTION STATS` reports
library and function counts. Through a separately serviced connection it
also reports the name, command arguments and elapsed time of a running
function, without waiting for its VM owner. During an EVAL call it
returns BUSY. Read-only
`FUNCTION HELP`, `LIST`, `STATS` and `DUMP` can queue in standalone
`MULTI/EXEC`. They observe the catalog at execution time, after WATCH and
per-command permission checks. LOAD, RESTORE, DELETE and FLUSH also queue
in standalone EXEC. Later commands in the same EXEC see the provisional
catalog; a rejected child does not erase an earlier successful child.
The source catalog and key edits share a single native transaction.
A failed commit restores the original library map without recompiling
unaffected closures. A standalone primary also propagates committed FCALL
afterimages and committed function catalog replacements in order, including
inside EXEC. A full sync resets the receiving library VM to the source
catalog; it does not copy Lua closure state. A connected standalone replica
admits catalog reads and FCALL_RO subject to its ACL and stale-data policy.
The allow-oom, allow-stale and allow-cross-slot-keys registration flags
follow the invocation policies described above. Unknown flags are not
supported. Lua library registration
uses a restricted environment distinct
from callback execution; the Redis API exposes the 8.12.0 compatibility
version in both phases. The dedicated thread owns library VMs;
nested commands run in the caller's transaction and use its ACL.
Function library sources (not closure heaps) enter the protected catalog
before the new library is published. In Write and Sync, the live Lua owner
waits for the command's configured WAL confirmation before publishing a
catalog mutation. Restore validates the complete
candidate and leaves unaffected closures live. An invalid payload or a
failed catalog commit does not publish the prepared library or its state.
The protected catalog is logged in the native WAL in Write and Sync, and
an RDB snapshot can also preserve it. A restart initializes new closures
from the recovered source; live closure counters are not persisted.
The ordinary client keyspace cannot address, evict or flush the catalog.

`tools/redis_compat/function_standalone.py` tests the implemented
standalone path with two clients and process restart, including RDB
exchange with Redis 8.12.0. `tools/redis_compat/function_lifecycle.py`
exercises RESTORE policies, failed mutations and bidirectional DUMP exchange.
`tools/redis_compat/lua_function_reads_multi.py` compares queued reads,
WATCH and permission revocation in RESP2 and RESP3.
`tools/redis_compat/function_wal.py` verifies both persistent modes with
forced restart and write errors injected before a new WAL frame, for both
direct and queued catalog mutations.

The optional scripting feature and its resource limits must be evaluated
against the deployment's workloads. It does not promise suitability for
arbitrary untrusted scripts. Do not enable
it in production until resource and admission boundaries have been verified.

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
| `BACKUP` | Native two-snapshot backup. See [backup and restore](../operations/server.md#backups). No Redis AOF files or manifests. |
| `WAITAOF` | Explicitly unsupported; native prefix confirmation is not Redis AOF sequence/FACK compatibility |
| `WAIT` | Tracks the supported replication acknowledgement contract; it does not imply Redis AOF persistence |

Native Write/Sync still apply when a TCP or embedded command mutates the store.
`INFO` reporting AOF disabled is compatible with native persistence being enabled:
they describe different mechanisms.

## Cluster operations

`CLUSTER REPLICAS <id>` and its `SLAVES` alias return node lines in the same
format as `CLUSTER NODES`. `CLUSTER LINKS` lists live incoming and outgoing
heartbeat sessions. Event masks and send bytes reflect synchronous writes,
not Redis event-loop internals. An idle link has no queued send buffer.

`CLUSTER FORGET <id>` closes the peer's links and persists a 60-second local
ban. Issue it on each remaining node. This implementation does not propagate
the Redis blacklist extension. `CLUSTER RESET [SOFT|HARD]` removes peers and
slot assignments. A primary with keys refuses reset. A replica discards its
data and becomes a primary. HARD also replaces node and shard IDs and clears
epochs. Take a backup before resetting a replica.

### Native slot transfer

Run these commands on the destination. Ranges are inclusive and disjoint.
Each task transfers slots from one source. STATUS returns an array of records
(RESP2 field/value pairs or RESP3 maps). The last 32 tasks are local to each
process. Cancellation is accepted only before handoff.

```text
CLUSTER MIGRATION IMPORT 100 109 200 200
CLUSTER MIGRATION STATUS ALL
CLUSTER MIGRATION STATUS ID <task-id>
CLUSTER MIGRATION CANCEL ID <task-id>
CLUSTER MIGRATION CANCEL ALL
```

Use two Nazo-State primaries without attached replicas, with matching codecs,
empty destination slots and enough free memory for the incoming data. Use [mutual TLS](tls.md) for node links.
Keep plaintext cluster buses on a trusted network. The peers check the cluster secret,
node IDs and slot claims. The transfer uses native records with a checksum,
absolute deadlines and eviction protection. It cannot exchange Redis
`SYNCSLOTS` frames. For mixed clusters use `MIGRATE` and `CLUSTER SETSLOT`.

One transfer per node can run at a time. The image limit is 32 MiB and
65,536 keys. Split large requests by slot range. The first copy runs before
cutover. Key enumeration scans the database. During handoff the source
suspends client admission, rechecks the snapshot and resends it if changed.
The destination checks and decodes the initial image before requesting
cutover. It suspends admission during installation and routing changes.
Large datasets or slow peers can delay unrelated clients during this interval.

The destination commits the image and runs the storage barrier before the
source releases ownership. The source removes data only after the destination
confirms its topology file. If release confirmation is lost, the destination
queries the source for up to three seconds while admission is suspended.
It proceeds only if the source confirms the persisted task ID and ownership
of every requested slot. A lost final acknowledgement retains the source
copy. This is not a distributed rollback or a restartable task.
Memory mode has no crash durability. A disconnect
during handoff may leave an unowned copy or conflicting routing views.
After failure, inspect both task records, `CLUSTER NODES` and
`CLUSTER COUNTKEYSINSLOT` on both nodes. Confirm the authoritative copy before
repairing ownership with `CLUSTER SETSLOT` or trimming unowned slots.
There is no automatic resume after restart.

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
