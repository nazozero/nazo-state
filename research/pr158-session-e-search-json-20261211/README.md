# Session E: independent Search and public JSON service capabilities

This candidate starts at `07a1ad5e3d4621da5670b8f2b277a92c38d5a213` on
`research/pr158-session-e-search-json-independence-20261211`. It contains no
local build or performance result. It does not modify the frozen scope
handoff or the ordinary-storage study sources.

PR #158 head `ff77e624151ad976ce7ef4440fe2a95b3e96c507` already accepts the
default-enabled service JSON boundary, based on research source `68b056d`.
Its parent `957537d372674d093e4de7215e989daa2dd28013` contains the accepted
compact command-family arity implementation. These are integration inputs,
not results to reimplement or replace from the older E source tree.

## Concrete feature issue

E's earlier service `search = ["json", "nazo-state/search"]` activates public
JSON commands and codecs whenever Search is requested. Native Search needs
Native JSON for JSONPath/projection, but the public JSON handlers are a
separate service capability. The accepted ff77 configuration already had
Search available with public JSON disabled; Search was then unconditional
in the service dependency.

This candidate changes only that feature edge to:

```toml
json = ["nazo-state/json"]
search = ["nazo-state/search"]
```

Defaults still enable both. Native Search retains its existing dependency
on Native JSON. A Search-only service build therefore retains Search query
and projection support while omitting public JSON commands, catalog entries,
module discovery and JSON RDB codecs. It does not substitute raw storage or
weaken opaque catalog ownership.

## Minimal source and test changes

- `Cargo.toml` removes the service Search-to-public-JSON edge.
- The JSON/EXEC/Search projection test requires both service capabilities.
  The old assertion that Search must activate public JSON is removed.
- Search cluster ACL cases expect `NOPERM` only for compiled JSON commands.
  With JSON absent, the same two uppercase/mixed-case requests must remain
  unknown commands. Hash Search and ordinary ACL cases remain active.
- The `Keys::Triples` and `Keys::AllButLast` enum/match guards from ff77 are
  retained, so metadata planning follows the public handler availability.
- The four individual capability-off CI gates keep public JSON and Search
  on, preserving their original isolation. In particular, the Vector-off
  gate still runs the Search Vector availability control; it does not hide
  a dependency problem by turning Vector back on.

No query, JSON algorithm, RDB format, snapshot publication, Native type tag,
ownership guard or storage implementation changes in this candidate.

## Common JSON/RDB oracles retained from ff77

| File | Relationship to ff77 |
|---|---|
| `tests/json_capability.rs` | Already byte-identical; left untouched. The 25-command boundary and Memory/Write/Sync opaque-document checks remain common source. |
| `src/replication/rdb/json_capability_tests.rs` | Restored byte-for-byte from ff77. The E differences were only a catalog constant/import alias and formatting. |
| `tests/protocol/json_capability.rs` | ff77 source retained, with only the projection test changed to `cfg(all(json, search))`. Exact EXECABORT bytes, queued-prefix nonpublication, Lua and TCP checks are preserved. |
| `tests/command_routes.rs` | Already byte-identical; left untouched. JSON cases keep their existing `cfg(json)` gates. |

The RDB oracle still checks legacy versions 0/2/3 and CBOR version 4,
unsupported JSON export, malformed trailing image rejection, exact existing
bytes/deadline/NOEVICT/catalog retention, and a zero publication callback on
failure. Its Memory/Write/Sync and reopen/checkpoint checks are not replaced
with a narrower codec-only check.

The new complete-suite gate uses:

```sh
cargo +1.100.0 test -p nazo-state-server --no-default-features \
  --features search,sentinel,vector,timeseries,probabilistic \
  --locked --message-format=json -- --test-threads=1
```

The same run executes the retained JSON absence oracles and enabled Search
inventory, Hash projection, transaction and ACL tests. Its actual Cargo JSON
must report exactly:

- Core: fixed-clock, json, key-watch, persistence, probabilistic, search,
  timeseries, vector.
- Service: search, sentinel, vector, timeseries, probabilistic; no default
  or json feature.

Conflicting duplicate artifact feature records fail. Raw Cargo/test output
and exact feature receipts are uploaded even on failure. A command line by
itself is not proof that JSON was disabled. The earlier full, reduced,
JSON-only and core-Search-on/service-Search-off gates remain. The combined
all-reduced gate again includes ff77's standalone `json_capability` target.

The existing correctness job retains its 25-minute limit. The new full-suite
closure and restored individual isolation builds add work; a timeout must be
reported as incomplete execution. There is no local compilation evidence
about the Search-on/Vector-off combination, and no capability is silently
reenabled to make that gate compile.

## A integration checklist

Use ff77 as the integration base. Apply E's Search/opaque ownership work
additively, then this independent feature correction. A whole-tree copy from
E's 3207-based branch would regress newer work even though a proper three-way
cherry-pick normally retains files added only on the target branch.

1. Preserve ff77's JSON routes, build-time ReJSON catalog filtering, module
   discovery, JSON replication-effect guards, JSON transaction cases and RDB
   codec guards. E already contains equivalent JSON production boundaries;
   they are inherited work, not another algorithm candidate.
2. Add E's Search service feature/stub, Search catalog filtering, FT suggestion
   gates, Search RDB auxiliary/suggestion guards and opaque source-admission
   paths. Keep JSON conditions dependent on `service/json`, including when
   Cargo unification enables Native JSON for Search.
3. Preserve ff77's JSON/RDB test bodies and exact errors. Add E's raw catalog,
   list/destination admission, expired scope and union fixtures alongside
   them. The JSON/EXEC/Search projection test requires both capabilities.
4. Preserve 957's `commands/catalog.rs::validate_family` compact metadata
   implementation and all three added files: `commands/catalog/family_arity_tests.rs`,
   `tests/protocol/catalog_family.rs`, `tests/support/family_contract.rs`.
   Only their FT.CONFIG-specific cases need Search feature gates. Keep the
   generic registered-family test active and use the generated compiled catalog.
   This candidate deliberately does not modify or recreate that implementation.
5. Merge `tests/protocol/mod.rs` as a union of the new-head catalog-family
   module, JSON capability module, E Search capability module, and the ordinary
   Search test module guarded by `cfg(search)`. Do not resolve its conflict by
   selecting the entire older E file.
6. Retain ff77's `research/pr158-20261211-json-boundary` evidence archive/index
   and convergence records as evidence for their recorded source. Preserve
   E's later `getrandom/std` compilation correction and capability-independent
   catalog constants where Search is optional. New integrated source needs
   its own refreshed source manifest and actual gates; old evidence does not
   automatically certify the merged SHA.
7. Keep individual capability-off tests isolated with the other capabilities
   on, and retain ff77's `json_capability` target in the all-reduced gate.
   Add the complete Search-on/public-JSON-off gate here and E's reduced,
   JSON-only and feature-union complete-suite gates.

For later performance comparisons, both arms must inherit the same accepted
ff77/957 product parent and profile, or use one exact integrated SHA across
feature closures. E's frozen 3207-based measurements remain evidence for
their own recorded SHA. Do not compare an old E full build with a newly
integrated reduced build and attribute the entire difference to capability
isolation.
