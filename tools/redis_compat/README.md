# Redis 8.12.0 client compatibility

Compatibility follows the [native architecture boundary](../../docs/protocol/redis-compatibility.md).
`compatibility_scope.json` records explicit exclusions; Redis AOF commands remain
in the reference inventory as unsupported, rather than passing or unverified.
`native_persistence_boundary.py` checks rejection without side effects and native
recovery, native BACKUP restore and CONFIG REWRITE restart. The cluster boundary
script checks invalid mutations and SYNCSLOTS rejection. `cluster.py` exercises
native transfer, expiry, peer links and removal, plus replica discovery with
`--failover`. These native checks do not count as Redis differential matches. Ordinary transactions,
RDB interchange, replication and native durability checks remain required.

## Running service checks

Build once with `cargo build --locked -p nazo-state-server`. Choose a group
by the behavior under test. Each group supports `--list`, `--only NAME ...`
and `--output DIR`. Use a fresh output directory for each revision. A failed
check leaves its diagnostics in place while independent checks continue.

* `native` runs offline tests, the dependency audit, [command scenarios](../command_cases.json),
  recovery and cluster checks without Redis. The command scenarios check every
  reply for errors and the final result of each sequence over RESP2 and RESP3.
  For a new data command, add a successful request with its setup to an existing
  scenario or add a scenario with an expected final reply. Use byte arrays for
  binary arguments. Run `cargo test --locked -p xtask sweep` to check coverage
  offline. The PGO trainer automatically reuses the requests in order.
  To test recovery alone,
  run `python3 -B tools/redis_compat/run_ci.py native --nazo-server target/debug/nazo-state-server --only native-persistence-boundary`.
* `clients` exercises redis-py, node-redis and cluster failover against real
  processes. It needs the reference distribution, CLI and client packages.
* `differential` compares specified behaviors against the pinned Redis
  distribution. The inventory also reads schemas from the reference source.
  See the [workflow](../../.github/workflows/redis-812.yml) for versions and
  exact invocations. List checks with
  `python3 -B tools/redis_compat/run_ci.py differential --list`.

Helpers that collect a reference alone report `comparison: reference-only`
and `equal: null`. For paired observations, the matrix counts identical
decoded RESP values separately from matches accepted by a named rule
(`matched_by_rule`). The summary also records `skipped_flows`.

## Scope and evidence

For the optional scripting build, Redis 8.12 is the host API oracle, not
the Lua-language oracle. Nazo-State uses Lua 5.5, while Redis uses Lua 5.1.
The Lua differential helpers report `host_checks` and separately declared
`language_checks`; declared differences check the exact result from both
engines rather than skipping mismatches. Run `lua_transport_deferral.py`
with a scripting-enabled server and `--output` to check an actual one-reactor
service, same-row contention, cancellation, and Memory/Write/Sync across
EVAL, queued EXEC, and FCALL. The additional `--drain-rounds` runs check
that ordinary traffic continues and the reactor responds while those peers
are still active after the final script is cancelled. This native scheduling
check does not count as a Redis differential match.

The matrix writes `inventory.jsonl` to the directory passed to `--output`. Querying `COMMAND` and `COMMAND DOCS` on the Redis 8.12.0 reference processes below yielded 715 distinct commands and subcommands. The official Debian bookworm package `6:8.12.0-1rl1~bookworm1` supplies the server and the four module binaries. The core reply schemas come from Redis tag `8.12.0` at `215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2`. A null schema means the supplied source does not describe it. A row records reference discovery. It acquires behavioral evidence only through the individual operations exercised on both servers.

| Reference process | Top-level | Including subcommands | Configuration |
| --- | ---: | ---: | --- |
| Bare standalone | 316 | 468 | Default server settings. The built-in Vector Set module registers 13 commands. |
| Distribution standalone | 461 | 693 | The four module load directives from the package configuration. RedisBloom 8.12.0, Search 8.12.1, RedisJSON 8.12.0, and TimeSeries 8.12.0. |
| Cluster | 316 | 468 | Cluster mode explicitly enabled, bound to loopback with no slots assigned. |
| Sentinel | 15 | 73 | Sentinel mode explicitly enabled, without monitored masters. Includes 22 entries exclusive to Sentinel. |

```sh
python3 -B tools/redis_compat/matrix.py \
  --redis-server /path/to/8.12.0/redis-server \
  --redis-cli /path/to/8.12.0/redis-cli \
  --modules /path/to/8.12.0/lib/redis/modules \
  --redis-source /path/to/redis-at-8.12.0 \
  --nazo target/release/nazo-state-server \
  --output /tmp/redis-8.12-comparison
```

The command launches disposable processes and returns a failing exit status when an observation differs. The output includes each request and both replies. Binary bulk replies use hexadecimal, and the first field distinguishes RESP types including null bulk, null array, and RESP3 null. RESP3 maps and sets are ordered for comparison. Request strings are literal apart from binary arguments which use hexadecimal. `insufficient arguments` exercises only the arity error. An equal error cannot qualify the operation's behavior.

The Cluster and Sentinel rows include explicit modes which need separate multi-process verification for replication, slot ownership and migration, promotion, reconnection and failover. Successful command registration or an empty-topology observation cannot qualify those behaviors. Vector Set and the Search query engine have independent command, index and persistence contracts.

The candidate must start in each requested mode. An unsupported Sentinel startup
is retained as `mode-unavailable`, never measured using a standalone process.
Successful reference `FT.CREATE` and `FT.SYNUPDATE` operations are followed by an
`FT.INFO indexing=0` barrier before dependent observations; the wait and its
condition are recorded. The candidate has no artificial sleep.

`flow-observations.jsonl` retains calls made by the existing ACL, client-control,
debug, stream and prepared-hash integration fixtures. `flows.json` binds each
flow to its source hash, assertions and successful command calls. Coverage
distinguishes these scoped flows, directly exercised scenarios, error-only
observations, diagnostics, arity and unverified entries. Every entry retains
`full_command_semantics: unverified`; matching selected cases is not proof of
every option or persistence behavior. `--skip-flows` is available for focused
matrix iteration and is recorded in the summary.

Live clocks are checked against each request's time interval. INFO framing and
mode, finite numeric diagnostic values and histogram consistency have separate
scoped checks. Backend allocator layouts and dynamic measurements are not
required to match Redis internals. All original responses and byte differences
remain in the evidence; these schema checks do not establish accounting accuracy.
`MODULE LIST` checks exact module names, compatibility versions, argument arrays
and RESP types. Its registration order and library paths identify the backend;
the native Rust modules report `builtin`. Both original wire replies and those
path/order differences remain recorded. This diagnostic check does not qualify
module command behavior or support for loading external binary modules.
Native Redis module loading is not a product implementation requirement: the
storage crate uses the host allocator. The server supports two native build
paths beyond OS bindings, AWS-LC for TLS and jemalloc for Linux GNU. CI checks
the dependency graph with both disabled and audits each exception. The CI dependency
audit records the locked normal/build dependency graph, build-script hashes and
native implementation paths in every transitive package for Linux, macOS and
Windows. `--target all` also checks inactive platform branches and currently
rejects the WASI component-ABI allocator archive brought in by `getrandom`; WASI
is not a validated pure-Rust deployment target. The independent Redis reference
and fault-injection test programs are outside the product graph.
