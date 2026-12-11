# Session D: common public oracle for native on-demand Lua resources

This test-only tree starts at session A's
`7b434a55b2d6718453ed5857234efed7c9eda8cb`. It supplies a public baseline gate
for the separate native on-demand resource candidate. No production code,
dependency, feature declaration or runtime signature changes here.

The complete cache trace and both entry-point adapters come directly, through
native Git, from `4d6bb451020e2b528fca8f189ef9521b7769dbc0`. Four inherited
files are byte-identical: the shared trace, embedded adapter, directory helper
and TCP adapter. The new A tree still exposes the same public Memory/Write/Sync
constructors and connection command API; the existing TCP `Server`, `frame`,
`hello` and `message` interfaces also match. The internal EngineSource/View
refactor is not accessed by the oracle.

Only two existing files receive additive module declarations. The embedded
test entry preserves A's existing file-level `cfg(feature = "lua")`. The TCP
entry gates only the new `script_cache_contract` module on that feature. All
ordinary protocol tests, all previous Lua tests, other capability gates and
the original TCP Directory/Server harness remain unchanged. Removing the two
new declarations reproduces the complete original entry files byte for byte.
The inherited directory helper is needed only by the embedded adapter; the
TCP adapter continues to use A's existing fixture.

## Shared public assertions

Both exact targets execute the same trace in RESP2 and RESP3 under Memory,
Write and Sync. The trace includes the first real EVAL, two connections sharing
one runtime, independent live runtime caches (including two embedded runtimes
over one native store), exact 500-entry LRU boundaries, pin/unpin protections,
lookup spelling and malformed input, compile and runtime errors, writes before
runtime errors, function calls, both SCRIPT FLUSH modes, and normal close/reopen.
The reference uses logical timestamps in a BTreeMap; it does not inspect cache,
worker, OnceLock, source-lease or completion-queue fields.

Embedded Memory recreates the runtime over the retained host store and also
checks a newly created store is empty. Write/Sync close and reopen the actual
native store. TCP verifies normal SHUTDOWN EOF and exit code zero before reuse
of a durable path. Every active script hash disappears after runtime recreation,
while ordinary data, error prefixes and functions follow the native store's
existing contract. There is no crash, power-loss or Write-as-fsync claim.

Exact target/name pairs are unchanged from the inherited public oracle:

```text
lua_runtime:
  cache_contract::public_cache_contract_is_shared_by_embedded_connections_and_native_storage
tcp:
  protocol::script_cache_contract::public_cache_contract_is_shared_by_tcp_and_native_storage
```

Run identical sources, full features, compiler and optimized profile on the
common parent and candidate before measurements. The candidate's additional
private resource tests and public RNG/reset tests remain additional gates;
they are not substituted for these common baseline targets.

## Evidence boundary

`lua-on-demand-common-oracle.json` records inherited byte identities, the seven
public source fingerprints, exact names and the additive-entry proof. This
construction performed native Git source checks, rustfmt parsing/formatting
and `git diff --check` only. It did not compile or run the new A-based test tree
locally. A prior result on the older common tree does not establish a pass on
this native architecture; both optimized arms still require isolated Actions.
