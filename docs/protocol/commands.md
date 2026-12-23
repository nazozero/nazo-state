# Numeric databases and native commands

```rust
use nazo_state::NazoState;
let state = NazoState::new();
state.set(b"language", b"Rust")?;             // DB 0
let queue = state.select(1_000_000);
queue.rpush(b"jobs", &[b"index", b"compact"])?;
assert_eq!(queue.lpop(b"jobs")?.as_deref(), Some(&b"index"[..]));
assert_eq!(state.key_type(b"jobs")?, "none");
```

`select(u64)` opens an independent handle. A TCP connection starts in DB 0 and `SELECT` changes its own selection. TCP defaults to the 16 Redis standalone databases (0–15). Append `--databases N` to the server command line to configure 1 through 2,147,483,647 databases, or `--databases unlimited` to accept sparse IDs through `u64::MAX`. Rust handles always accept the full range. An empty selection creates no per-database table, shard, worker, journal or file. One physical namespace covers all numeric databases. Ordinary DB 0 keys retain their bytes. Nonzero database keys and DB 0 keys starting with `0xff` carry a nine-byte prefix. Use `Keyspace::select(&store, id)` over a `WriteStore`, `DurableStore` or `PublishFirstStore` to access the same keys and formats from Rust after closing the server. Named Rust codec collections remain application-owned handles.

| Family | TCP command coverage | Representative native calls |
|---|---|---|
| Key and String | `TYPE`, `GET`, `SET` with options, `SETNX`, `GETSET`, `GETDEL`, `GETEX`, `SETEX`, `PSETEX`, `STRLEN`, `GETRANGE`, `SETRANGE`, `APPEND`, `MGET`, `MSET`, `DEL`, `EXISTS`, `INCR`, `DECR`, `INCRBY`, `DECRBY` | `get`, `set`, `read`, `set_nx`, `mread`, `mget`, `mset`, `incr(key, delta)` |
| Expiration | `TTL`, `PTTL`, `EXPIRE`, `PEXPIRE`, `EXPIREAT`, `PEXPIREAT`, `PERSIST` | `ttl`, `pttl`, `expire`, `pexpire`, `persist` |
| Hash | `HSET`, `HMSET`, `HGET`, `HEXISTS`, `HDEL`, `HLEN`, `HGETALL` | `hset(key, field, value)`, `hread`, `hgetall` |
| List | `LPUSH`, `RPUSH`, `LPOP`, `RPOP`, `LLEN`, `LINDEX`, `LRANGE` | `lpush`, `rpop`, `lrange` |
| Set | `SADD`, `SREM`, `SCARD`, `SISMEMBER`, `SMEMBERS` | `sadd`, `sismember`, `smembers` |
| Sorted set | `ZADD` (score/member pairs), `ZREM`, `ZCARD`, `ZSCORE`, `ZRANGE` by rank with optional `WITHSCORES` | `zadd(key, member, score)`, `zscore`, `zrange_withscores` |
| Stream | `XADD`, `XLEN`, `XRANGE`, `XREVRANGE`, nonblocking `XREAD [COUNT n] STREAMS`, `XDEL` | `xadd`, `xrange`, `xread`, `xdel` |
| Bitmap | `GETBIT`, `SETBIT`, `BITCOUNT` over the complete string | `getbit`, `setbit`, `bitcount` |
| Pub/Sub | `SUBSCRIBE`, `UNSUBSCRIBE`, `PUBLISH` on literal channels shared across DBs | `subscribe`, `publish`, `Subscription::try_recv` |
| Vector set | `VADD`, `VREM`, `VSIM`, `VCARD`, `VDIM`, `VEMB`, `VINFO`, `VLINKS`, `VGETATTR`, `VSETATTR`, `VISMEMBER`, `VRANGE`, `VRANDMEMBER` | `vadd_with`, `vsearch`, `vemb`, `vlinks` |

`XREVRANGE` visits the existing forward-packed stream in reverse ID order. It skips field data while scanning and retains at most the requested number of borrowed records for a positive `COUNT`. It does not provide an indexed backward seek.

For nonblocking `XREAD`, the special ID `+` reads the last surviving entry in that stream, regardless of `COUNT`.

TCP `SCAN cursor [MATCH pattern] [COUNT count] [TYPE type]` uses an opaque cursor for the selected logical DB. Scan until it returns `0`, even if intermediate pages are empty. A continuously live key is not skipped when a table grows, shrinks or changes its physical representation; repeats are possible. Cursor values are instance-local and invalid after restart. COUNT is a hint capped at 64 hash prefixes per call. MATCH accepts binary glob patterns up to 1,024 bytes. Oversize replies or a pattern that exhausts the per-call work budget fail explicitly rather than advancing past unreturned keys.

TCP `BLPOP`, `BRPOP`, `BLMOVE`, `BLMOVEM`, `BRPOPLPUSH`, and `BLMPOP` in Memory and strict Write/Sync modes park the connection rather than blocking an I/O worker. They accept up to 16 keys (4 KiB each), use left-to-right key priority and FIFO wakeup on a shared key, and accept a finite timeout in seconds or zero for no timeout. Each pop or move is one atomic store operation. A move preserves the source deadline when both keys are the same and does not consume the element if the destination has the wrong type. `BLMPOP COUNT` accepts at most 256 elements and respects the response size limit. The service bounds parked requests to 4,096 and 16 MiB of accounted waiter state. Inside MULTI these commands try once at EXEC, see earlier staged operations, and return null when no source has an item. They never park the connection inside a transaction. Nonblocking LMOVE, LMOVEM, and RPOPLPUSH use the same atomic move, without registering a waiter. Publish-first is not supported.

Stream consumer groups are supported for nonblocking `XREADGROUP` (up to 16 streams in Memory and strict Write/Sync; one stream in publish-first), with `COUNT`, `NOACK`, new entries (`>`) and a consumer's pending history. The service also supports `XGROUP CREATE [MKSTREAM] [ENTRIESREAD n]`, `DESTROY`, `CREATECONSUMER`, `DELCONSUMER`, `SETID id|$ [ENTRIESREAD n]`, `XACK`, `XACKDEL` and `XDELEX` (KEEPREF, DELREF, ACKED; up to 256 IDs), summary/range `XPENDING`, `XCLAIM`, and cursor-based `XAUTOCLAIM` with optional `JUSTID`. `XAUTOCLAIM` reports deleted message IDs, accepts `COUNT` up to 256, and examines at most ten times the count in pending records. Group progress, consumer ownership and the pending list are journaled atomically with the stream. `XDEL` does not implicitly acknowledge a pending entry. Limits: 32 groups per stream, 256 consumers and 4,096 pending entries per group, 256-byte names, 4 MiB encoded group metadata and 256 deliveries per stream per call. A multi-stream read publishes its delivery state as one atomic update; a failed reply cannot advance one stream without the others. `XREADGROUP BLOCK` parks the TCP connection in Memory and strict Write/Sync, using millisecond timeouts (zero means no deadline). A request containing a pending-history ID returns immediately. New entries wake each waiting group independently and group destruction wakes affected readers with `NOGROUP`. Wait state is bounded to 4,096 requests and 16 MiB separately from blocking lists. Committed deletes (including transaction and grouped pipeline deletes), replacement with another type, and TTL expiry also wake blocked readers for revalidation. The waiter observes only its keys and their current deadlines, including TTL edits and PERSIST; there is no periodic scan for blocked streams. `XCLAIM` accepts `FORCE`, `IDLE`, `TIME`, `RETRYCOUNT`, `LASTID` and `JUSTID`. Publish-first blocking is not supported.

`XINFO GROUPS`, `XINFO CONSUMERS`, and `XINFO STREAM [FULL [COUNT n]]` expose stream, group, and consumer statistics from a single snapshot in RESP2 and RESP3. The stream uses a packed layout rather than Redis's radix tree, so it omits radix-tree and unsupported Redis idempotent-producer diagnostics. `SETID` moves the group's read cursor without acknowledging pending entries; the read counter and lag are null when unknown. Stream metadata uses the current pre-release packed format; older pre-release stream values are not compatible.

Vector sets store normalized FP32, per-vector int8 (`Q8`, the default), or bit-packed sign vectors in a persisted HNSW graph. `VADD` accepts binary FP32 and textual VALUES, REDUCE, M, EF, CAS and SETATTR. `VSIM` accepts vectors or a stored member, graph EF, an exact TRUTH scan, EPSILON, attribute FILTER expressions, FILTER-EF, WITHSCORES and WITHATTRIBS. The TCP and embedded paths share the index and the transaction backend. Each key has a 64 MiB encoded-size limit and supports up to 65,536 dimensions. Searches borrow nodes under the shard read guard. Edits rebuild the packed value, retaining its TTL, so write cost grows with the set size. CAS and NOTHREAD use synchronous execution. Redis Query Engine vector fields have their own schemas and distance metrics.

The `search` feature indexes matching HASH and JSON documents in DB 0. TCP and the embedded command session share `FT.CREATE`, `FT.ALTER SCHEMA ADD`, `FT.SEARCH`, `FT.TAGVALS`, the alias commands, `FT._LIST` and `FT.DROPINDEX` without DD. `FT.INFO` reports index definitions, attributes, indexed document count and indexing status. Source documents, schemas and aliases share the persistence contract. The search cache builds from consistent source snapshots, checks changed shards and expiration deadlines, and reconstitutes secondary indexes after restart. Each index has a 256 MiB estimated working-set budget and an 8 MiB source-document limit.

Vector fields implement FLAT, multilayer HNSW and single-layer SVS-VAMANA with COSINE, squared L2 and inner product. HNSW SQ8 trains per-coordinate means and quantizes each centered document. SVS compression requests use the open-source GlobalSQ8 fallback, with a shared scalar range across training coordinates. Search supports KNN, standalone VECTOR_RANGE, PARAMS, simple text, tag unions, inclusive numeric ranges, projection, sorting and result limits. More complex query syntax, aggregation, cluster-wide search, asynchronous query execution, disk-based vector indexes and Redis-specific diagnostic counters have outstanding compatibility gaps. Approximate results depend on graph construction, calibration and floating-point evaluation.

A collection belongs to one key. Small values can use a compact encoding. Large collections can be edited through resident structures under the same shard lock. A caller requesting contiguous bytes may pay for materialization. Bitmap operations use ordinary strings. See the [data contract](../integration/data-contract.md).

## Scripting boundary

Default builds of the standalone service and embedded command API do not
link a Lua interpreter. The optional `lua` feature enables `EVAL`, `EVALSHA`,
`FCALL`, their read-only variants, `SCRIPT` and `FUNCTION` through the
shared command service. See [Redis command compatibility](redis-compatibility.md)
for language, resource-budget and native-architecture boundaries.

## Transactions and blocking commands

`MULTI`, `EXEC` and `DISCARD` support a bounded queue: up to 64 commands and distinct keys and 256 KiB of queued arguments and metadata. The queue accepts basic string commands (`GET`, `SET`, `SETNX`, `GETSET`, `GETDEL`, `SETEX`, `PSETEX`, `MGET`, `MSET`, `STRLEN`, `APPEND`, `GETRANGE`, `SETRANGE`, `INCR`, `DECR`, `INCRBY`, `DECRBY`), `PING`, `UNWATCH`, `DEL`, `EXISTS`, `TYPE`, `TTL`/`PTTL`, and the supported nonblocking Hash, List, Set, Sorted Set, Bitmap and vector commands. It also accepts `XADD`, `XDEL`, `XLEN`, `XRANGE`, `XREVRANGE`, `XGROUP`'s and `XINFO`'s supported key-based subcommands, `XACK`, `XACKDEL`, `XDELEX`, `XPENDING`, `XCLAIM`, and `XAUTOCLAIM`. The supported blocking List commands run immediately inside EXEC without registering a waiter. BLMOVEM supports COUNT/EXACTLY (up to 256) and OBO/BULK. EXACTLY cannot move a partial batch; a later waiter may proceed when there are too few items for an earlier EXACTLY waiter. Successful queued list pushes and cross-key moves wake parked consumers only after the transaction's commit. A queue-time error aborts `EXEC`; command errors during execution are array elements and do not roll back other commands. The final write set is committed as one record rather than as an ordered pipeline prefix. `WATCH` / `UNWATCH` provide per-key optimistic transactions in those modes. A watched key changing, including a same-value write, or passing its observed deadline makes `EXEC` return null without running queued commands. Watched keys can be from multiple logical databases; those keys and the queued command keys count toward the same 64 distinct keys at `EXEC`. Watched keys are limited to 4 KiB each. Queued `SELECT` switches the database for subsequent operations. The `EXPIRE` family, `PERSIST`, `GETEX`, `EXPIRETIME` and `PEXPIRETIME` see earlier changes in the same EXEC and share its recovery frame. A deadline-only change can use a compact WAL operation. The queue also handles plain and consumer-group Stream reads without parking and support stream trimming.

## Protocol and request limits

Connections start in RESP2. `HELLO 2` and `HELLO 3` negotiate per connection, including mid-pipeline. RESP3 replies use native nulls, maps, sets, doubles and Pub/Sub pushes. The public `nazo_state_server::resp_codec` module reads and writes all RESP2 and RESP3 wire types, including attributes associated with the next value and streamed strings and aggregates. Socket requests accept arrays of command arguments as well as quoted Redis inline command lines. The table above describes command support, independently of the wire value codec. Each slow subscriber has a bounded inbox and workers resume partial writes on socket readiness.
The service accepts up to 1,048,576 framed arguments within the command-size bound. Atomic `MGET`, `EXISTS`, `DEL` and `MSET` accept up to 64 distinct keys. Repeated keys retain their command-specific semantics.
Each RESP bulk string may contain up to 64 MiB. A complete request or encoded
`MGET` reply may contain up to 64 MiB + 64 KiB, including framing. Buffers grow
on demand; a large transfer needs memory on both peers. Connection limits do
not cap dataset memory. The native API has no RESP bulk limit.
