# Session D: shared public script-cache contract

Status at 2026-12-11 23:32 CST (15:32 UTC): source-only common oracle.
The common production base is `c390072ffdecf14382b3b8bde7f8c5929cbe1e28`.
No production cache, Lua engine, dependency, build profile or expected command
semantics is changed by this oracle. The later `2afc8ddad56f3693881347242249506f7ea93fef`
EVALSHA identity optimization is deliberately absent from this common base;
its separate performance counterexamples remain evidence against unconditional
adoption. This document makes no new performance or product-test pass claim.

## One independent reference, both entry points

`crates/nazo-state-server/tests/support/cache_contract.rs` contains one command
trace used without copying or specialization by the embedded and TCP adapters.
Its LRU reference stores a logical last-access timestamp in a `BTreeMap` and
finds the oldest eligible entry by minimum timestamp. A pinned entry has no
eligible timestamp. It does not call production helpers or copy the production
hash-key representation or recency queue. All assertions use command replies,
ordinary native keys and the `SCRIPT EXISTS` public interface.

The adapters run Memory, Write and Sync under RESP2 and RESP3: six cells per
entry point, twelve cells in total. Each cell opens two connections to the
primary runtime and one connection to a separate live runtime. Embedded
deliberately supplies both runtimes the same host-owned native store, proving
the cache boundary is the runtime rather than the data store. TCP uses two
server processes and separate native paths. Commands alternate between the
primary connections, so cache
population, recency, pins and flushes are checked as shared runtime state.
The independent runtime receives its own script and flushes in both directions
prove that neither runtime owns the other's cache.

The existing TCP `Directory` fixture is factored unchanged into
`tests/support/directory.rs` and reused by both entry points. TCP continues to
use the existing `Server`, request encoder, HELLO check and complete-reply
reader. It closes all clients, requests `SHUTDOWN NOW`, observes EOF and requires
exit code zero before reopening. The fixture's kill-on-drop fallback is not
accepted as successful normal shutdown.

## Observable contract

| Area | Assertions |
| --- | --- |
| Exact capacity | Full known-presence comparisons at 499, 500 and first overflow; exactly 500 evictable entries, with pins outside this budget. |
| Access order | Successful hit on the current newest, oldest and middle entry; uppercase and lowercase EVALSHA, EVALSHA_RO, and repeated EVAL all use the expected access order. The next overflows identify the exact reference victims. |
| Non-promoting queries | Lowercase EXISTS succeeds, uppercase EXISTS misses; empty, 39-byte, 41-byte, nonhex and non-UTF8 digests miss both EVALSHA verbs. EXISTS and misses are followed by an overflow that must evict the unchanged oldest entry. |
| Pinning | Fresh source plus oldest/newest/middle EVAL sources are SCRIPT LOADed, duplicate LOADed and subsequently EVALed. A complete 500-source replacement cycle proves the pins were not reintroduced into eviction. |
| Compile failure | EVAL and SCRIPT LOAD of invalid syntax return the same compilation error frame; the SHA remains absent. A following insertion still removes the previously oldest entry. |
| Runtime failure | A script writes a native INCR prefix then raises an error. The source remains cached, both SHA spellings reproduce the complete original error reply, and each write prefix is visible. |
| Flush | Both SYNC and ASYNC remove every known entry, including pins and runtime-error sources; old SHA calls miss. Native effects and functions survive. An independently cached source survives the other runtime's flush. |
| Reuse after flush | Refill a full 500-entry working set and overflow it again, detecting stale recency slots or stale occupancy counts. |
| Lifecycle | All active script hashes miss after creating a new runtime. Data, error prefixes and function definitions follow the lifetime of the native store, as specified below. |

Every successful script reply is checked exactly; every presence result is
compared with the independent reference. Compile and runtime errors must decode
as exactly one complete RESP error frame. Runtime errors must contain the
expected marker and exact script SHA/line suffix; later EVAL/EVALSHA executions
must reproduce the first complete reply byte for byte. This avoids inventing a
Lua compiler diagnostic while still rejecting wrong errors and extra replies.

The trace needs roughly 1,500 EVAL requests per cell. Those are finite semantic
transitions, including the full eviction and post-flush refill cycles; this is
not a throughput test and does not repeat the separate 10,000-hit EVALSHA
identity study.

## Native store and reopen boundary

At the final normal command replies, the three native counters are: ordinary
script effects `3`, writes before runtime errors `4`, and function effects `3`.
The cache contains a pinned source, ordinary evaluated sources and the runtime
error source. Reopen checks every active digest is absent, checks both SHA
spellings for representative sources, and then checks the native counters and
function behavior.

- Embedded Memory destroys and recreates the runtime while retaining the
  host-owned `ByteStore`: data and function definitions survive, cache does not.
  It also creates a new `ByteStore` and requires data and functions to be empty.
- Embedded Write and Sync close the actual native store after command replies,
  reopen it from its existing path, and require counters `3/4/3`. A new FCALL
  and EVAL must both return `4`; the resulting native counters are `4/4/4`.
- TCP Write and Sync perform the same public checks after normal server
  shutdown and restart against the same native path.
- TCP Memory starts a new process with a new memory store: all three keys are
  null and FCALL reports `Function not found`; its script cache is also empty.

Write-mode checks are normal-close/reopen checks after ordinary acknowledgments.
They do not reinterpret Write acknowledgments as fsync, claim rollback of
writes before script errors, or establish crash/power-loss recovery.

## Exact validation targets and current limits

Run the identical oracle on both the common parent and each production
candidate under the same toolchain/features/profile:

```sh
cargo test --locked -p nazo-state-server --test lua_runtime cache_contract::public_cache_contract_is_shared_by_embedded_connections_and_native_storage -- --exact --test-threads=1
cargo test --locked -p nazo-state-server --test tcp protocol::script_cache_contract::public_cache_contract_is_shared_by_tcp_and_native_storage -- --exact --test-threads=1
```

During construction only rustfmt parsing/formatting and `git diff --check`
were performed. The formatter was rustfmt 1.11.0-stable, dated 2026-11-25,
with edition 2024 and `skip_children=true`. These checks are not Rust type
checking, product compilation, execution of these tests, or a Rust 1.100
toolchain compatibility result. Product builds and runs are reserved for the
isolated Actions environment; the shared host's heavy-work lock is held by G.

These tests cover public cache semantics and normal lifecycle only. They do
not establish CPU, allocation, P99 or throughput improvement; exercise worker
panic or crash recovery; or assert internal cache layout. The source manifest
must preserve all common-base entries and only refresh the actual test/doc
paths changed here, leaving the base `script.rs` hash unchanged.
