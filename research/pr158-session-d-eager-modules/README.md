# Session D: optional Lua on the minimal eager worker baseline

Base: **`1267f6822fb2c9bfd1eaec2fa6718b7966be413a`**, tree
`6aec8fca23167050ed9e47081036cecf6eaaad24`. This is the published eager-worker
correctness research head. Its production changes are the independently
validated receiver-unwind and reactor-dispatch fixes, `b4b65e57282a71c97e73d8bc73c8617c0a5932d3`
and `f03198d52ed4b49ab67f8fb0f82844a7a743b079`.

## Exact source composition

This branch ports the Lua feature delta **`bd3d480a..dcfbaac8`** without its
historical lazy-worker ancestors, then applies the disabled-Lua closure from
**`191815e8`**. Only the server source, capability tests and existing test cfg
changes are ported. Historical research archives and performance claims are
not part of the port.

`script/work.rs`, its correctness tests and `admission.rs` remain byte-for-byte
identical to the eager base. The reactor keeps its original eager
`Arc<Completions>` and unconditional per-turn `take()` when Lua is enabled;
only four Lua cfg attributes are added. Runtime binding keeps the original
`work::install(db.clone(), &waiters)` before serving. It does not introduce a
lazy `configure`, optional completion queue or in-flight counter.

The old lazy branch's `tests/protocol/lua.rs` did not exist on the eager base
and is not imported. The existing eager worker correctness tests remain the
worker oracle. `protocol/lua_capability.rs` is the separate shared public
feature-discovery/ordinary-atomicity/Memory-Write-Sync ownership oracle.

`source-equivalence.json` records the protected eager-source hashes, the exact
four-attribute reactor transformation and the minimal binding transformation.
The other ported files are checked against the reviewed feature-plus-closure
source. These are source identity checks, not execution results.

A small follow-up removes three no-Lua `let _budget = ();` bindings in common
tracking. The existing unit payload is returned directly where required;
Lua reservation creation, transfer and Drop order are unchanged. This avoids
leaving meaningless unit bindings for the new strict no-Lua lint gate, rather
than suppressing that gate. No Clippy execution is claimed before the runner.

## Disabled capability and remaining-state closure

Without `lua`, optional interpreter/library dependencies, script/function
dispatch, script configuration, VM/cache/library owners, worker installation,
completion ownership, Lua admission state and script routing are absent.
Ordinary Native and EXEC scopes, ACL key context, diagnostics, notification
pipes, pub/sub, pause controls, replication effects and persistence remain.

The historical no-Lua CI had 16 ordinary-library warnings and 12 unit-test
warnings. This closure removes the remaining Lua-only ACL check, error hook,
FUNCTION publication interface, running constants and BUSY-script pause
variant, including all implementations and uses. It also removes the Lua OOM
TLS/restore field, nested Lua reply count and worker-only remote notifier slot
from no-Lua objects. `UndeclaredKey` keeps its type and error text for Native
and EXEC while only Lua retains the key-byte payload used by its downcast.

The four additional ordinary-library warnings are closed without `allow`:
`route_scoped`, `effects::owner`, the effects-test `Cell` import and generated
metadata's `no_script` field remain available under `test` where existing
non-Lua tests actually use them. The metadata field and generated initializer
share the same condition.

The opaque `function_catalog::KEY` remains independent of executable Lua.
Native recovery retains its exact persisted row. Unsupported function RDB
import/encoding still rejects before replacing live data or reporting success.

## Integration and evidence scope

A owns the EngineSource/View, neutral RDB and JSON composition. Apply these
Lua capability hunks to that composition; do not restore older whole files.
F's replication/Cluster feature axes are not introduced or changed here.
TimeSeries Explicit/native fanout and common ACL context remain independent
of Lua; G's named legacy Lua tests are a separate integration gate.

This source commit is followed by an independent validation-tools commit.
Local work is limited to static source, formatting and manifest checks.
No local compilation, service, test or performance run is performed. New
remote results must identify this exact eager composition; the original
`dcfbaac8` success is historical feature evidence, not its acceptance result.
