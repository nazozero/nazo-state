# Session E: JSON and Search capability closure port

## Status and provenance

**Unvalidated source checkpoint, not an integration recommendation.**

This is a current-tree port prepared from PR #158 head
`3207c15d75d926846fde6d3e368d4de81a4dca3d` on branch
`research/pr158-session-e-capabilities-20261211`. Compilation, runtime correctness
checks and performance experiments for this port have **not** run yet. Source
parsing/format checks and `git diff --check` are static checks only.

The immediate parent is the separate destination-indexing source checkpoint
`a0eb5352a36fb8e39ecd2b70b0dea152e372c065`. Its README records the small frozen-parent
TCP observation, which returned no stale query result. That observation neither
executes nor validates the new destination correction or this capability port.
Both source checkpoints require compilation and runtime validation before an
integration decision.

The retained prior evidence and candidate objects are in
`research/pr158-performance/capability-isolation-20261211`. The source candidates
are JSON closure `022b98bb338900d3ed823e55d1bcaa9e8e74de37` and final opaque Search
admission `46710d1b768ef219dfc8c71de093657ba89b933c`. Their common ancestor with
the current PR head is `e4a40e4b7482520bbe78d6feb6a8da38b26fdd8f`; neither entire
branch was merged. The old final common-oracle parents recorded in that evidence
(`1af6b451699746b156bf590caf517233efa7c01d` for JSON and
`d2d72dc36c789460886a0b5a6b86c417dc560cfa` for opaque Search) are evidence identities,
not checkoutable parent objects in the supplied candidate bundle.

The selected production ancestry is:

| Concern | Retained commits |
| --- | --- |
| Opaque namespace and additive feature admission | `ac86592`, `19d9c08` |
| Admission under existing write guards and unconditional borrowed updates | `cb751979` |
| Generic PublishFirst whole-keyspace scopes | `4de45dd` |
| Service Search compile closure and capability-error translation | `8bd8e93` |
| Service JSON compile closure | `cd697930` |
| Final native/overlap admission, encoded expiry and batch boundaries | `5c5cb154`, `72a5428f`, `f74b6cfe`, `91eb8edb`, `f4dd6be`, `46710d` |

The final test bodies include the corrected `198c69b` backend-specific batch
oracle. The old claim that every Native backend must reject 65 distinct keys is
not inherited: ByteStore and ordinary PersistentStore accept those transactions;
PublishFirst retains its existing distinct-key bound. An oversized positional
input containing repeated instances of one key remains deduplicated.

## Current-tree adaptation

The server now owns explicit `json` and `search` features. Defaults retain both
alongside the existing Sentinel, Vector, TimeSeries and Probabilistic features.
Server `search` implies server `json` and core `search`; the fixed core dependency
requests only `fixed-clock` and `key-watch`. Core Search still implies core JSON.
The existing unconditional Native suggestion API is retained. Its independent
trie has no JSON or Search query dependency; only service suggestion commands and
their RDB codec follow the service Search feature. The old candidate's optional
top-level `suggest` feature is deliberately not part of this adaptation.

Command implementations, metadata generation, ACL categories, transaction
planning, module discovery, configuration, Search coordinators, blocked query
state and module RDB codecs follow the server feature selection. A Search-absent
catalog is a zero-sized service stub. Lua `cjson` remains independent of RedisJSON.

The current `replication/rdb.rs`, `replication/primary.rs` and
`replication/follower.rs` layout is retained. The old candidate's neutral Cluster
and Replication restructuring is not part of this port. JSON RDB tests call the
current `primary::State::snapshot` entry point. The current effects collector and
its unwind behavior are preserved. Search-specific replication command rewrites
compile only with Search; generic replication continues to use its current code.

Current-tree List script/EXEC redo tests retain their ordinary List and WAL
coverage when Search is absent; only their index setup and index observations
are conditional. Existing Vector, TimeSeries and Probabilistic tests retain their
own feature boundaries. The current MULTI error contract is preserved:
`ERR command not supported in MULTI`, followed by `EXECABORT`.

The Search borrowed-update epoch fallback is unchanged. The prior deterministic
expired-row and panic counterexamples against removing that fallback still apply.

## Separate destination-overwrite correction

The current-tree static review found an additional correctness gap beyond the
old capability cases. MSETEX, BITOP and its private BITROAROP replay form,
ZRANGESTORE, and ZUNIONSTORE/ZINTERSTORE/ZDIFFSTORE could write an arbitrary
destination through raw `commit_commands`. The resulting HASH/JSON replacement
bypassed full Search projection maintenance as well as reduced-service opaque
admission. The four command entry points now use `indexed_commit`. The raw
transaction API remains available for physical restoration, expiry and other
callers with its existing contract.

This four-line routing fix is inherited from the immediate parent, separately
from capability closure. The independent
`crates/nazo-state-server/tests/search_destination_admission.rs` oracle uses only
the frozen baseline's APIs and a real Search catalog, and checks both query
results and physical document projection rows. Reduced-service refusal and exact
row-preservation cases remain in `tests/search_capability.rs`. Neither new suite
has been executed as part of this static port. BITROAROP is private replay syntax;
an ordinary client command is not an equivalent test of that entry point.
The parent oracle is unconditional because the frozen server always linked core
Search. This child adds its file-level `cfg(feature = "search")` after declaring
the server Search feature, so reduced-capability builds do not import that API.

## Reduced-build admission and its costs

Compile closure does not make persisted Search ownership disappear. The native
catalog key and physical metadata key recognition remain available without the
query engine. A reduced ByteStore keeps an `AtomicBool` recording catalog presence
instead of a Search cache. Mutating a raw physical key checks whether that key is
the catalog; the flag changes only for that key. This is required to recognize
physical restore, replay and direct physical replacement that can introduce or
remove persisted ownership.

Native writes check admission while holding their final source write guard.
Snapshot replacement acquires the corresponding keyspace guards, so an unlocked
negative hint cannot authorize a later write. For ByteStore's bounded borrowed
paths this adds a guarded presence load and branch. A catalog-present cold path
may release and reacquire the ordinary transaction guards; it must recheck before
publication. Persistent and PublishFirst batch paths validate every logical edit
before the first accepted edit or journal append. The overlapping-WAL path retains
the distinction between raw physical callers and Native callers, and evaluates
the latest accepted predecessor and catalog state in the actual group order.
Rejected members do not publish a prefix or register subexpiry work.
Reduced-core overlap queue entries carry Native/catalog/subexpiry classification
bits and the group admission selector inspects its members. This is another real
cost to measure, even for a group containing only physical writes; no struct-size
or timing claim is inferred from the source layout.

The service also performs its own admission when its Search feature is absent
but another workspace consumer enables core Search through Cargo feature
unification. Its `indexing` wrapper therefore cannot infer service permission
from the core crate's feature flags. Built-in Memory, Persistent, PublishFirst,
logical database and staged wrappers forward the ownership state. A custom
backend that can contain persisted Search catalogs must supply the same state
through the corresponding backend/engine hook.
In the feature-unified case, presence comes from the existing core Search cache's
invalid/catalog state, rather than the reduced core's single Boolean. The service
does not erase a core capability explicitly enabled by another consumer.

The reduced service currently routes some operations through guarded borrowed
updates or transactions instead of its full-feature fast paths. In particular,
reduced service multi-key replacements deduplicate into a `BTreeMap`, collect
keys and allocate transaction edits; this is a real remaining cost. Permanent
persistent service puts also use the generic borrowed guard rather than the
full-feature service's group selector. The core final-admission fast paths do not
remove these service-layer costs. No throughput, latency, CPU or memory benefit
is claimed for this port, and disabling a capability is not used as an equivalent
workload performance comparison.

When an opaque catalog exists, a reduced build conservatively rejects edits to
Search metadata and edits that introduce, replace or delete HASH/JSON document
values. It cannot inspect index prefixes or moved-document bindings. Thus an
otherwise unindexed HASH may also be rejected while such a catalog exists.
Unrelated native types remain writable; no-op and projection-preserving metadata
edits retain their existing contracts. Raw physical snapshot/replay interfaces
and deliberate whole-keyspace clearing keep their distinct physical contracts.

Admission failures are typed capability errors. The service translates them to
command errors without classifying a healthy store as failed or closing a healthy
connection. Module RDB export/import requires the relevant codec; unavailable
module images are rejected before installation, rather than silently dropping
opaque rows or metadata. Native persisted bytes remain readable and retained.

## Remaining validation gates

Existing archived pass/fail counts are evidence for the old sources, not results
for this adaptation. The first runtime gate should cover the changed boundaries,
using the root session's resource lock and pinned Rust 1.100.0 environment:

1. Compile the server in default, no-default, JSON-only, Search-only and
   no-default-server/core-Search-unified configurations. Confirm optional JSON and
   Search dependencies and commands disappear only in the intended configurations.
2. Run the inherited JSON RDB capability tests, JSON/Search embedded capability
   tests and selected RESP2/RESP3 TCP capability tests. Include the existing List
   redo test after its current-tree adaptation and retain the existing effects
   unwind regressions.
3. Run the inherited 8 Native admission tests, 5 overlap admission tests and
   2 public opaque-catalog tests for the reduced persistent core. The ignored
   crash helpers are subprocess fixtures, not additional successful assertions.
   Retain the final backend-specific 65-key and duplicate-position cases.
4. Check a full-feature build against the current baseline for JSON/Search
   execution, Vector combination behavior and the current cross-node Search
   tests. Cluster/Replication neutral restructuring remains coordinated with A/F.
5. Close the previous binary-handoff gap: full build writes a real native
   directory, a reduced build opens it and performs allowed/rejected operations,
   then the full build reopens it and checks document/index results, exact
   deadlines, protection metadata, WAL recovery and checkpoint recovery. Cover
   Write and Sync with both protocol versions where the protocol is involved.

The deterministic scheduling hooks are under `cfg(test)` and absent from normal
production builds. The field-expiry test helper only makes a real producer
maintenance tick eligible; it does not fabricate data, deadlines or registration.
Any parent/candidate performance experiment must use identical common oracles,
feature selections, durability contracts and query/update semantics.

## First CI feedback

The first push at `4bbacc6e` compiled the default ThinLTO service and passed
release-correctness in [run 48756792146](https://github.com/nazozero/nazo-state/actions/runs/48756792146).
The all-features Clippy gate stopped on an obsolete internal RDB metadata wrapper
and a redundant return binding in database swap; later correctness steps did not
run. This follow-up removes that now-unused wrapper (the shared catalog classifier
already owns its former callers), returns the same swap result directly, and
shares the destination oracle type alias. It suppresses no lint and makes no
new runtime claim. Original failing logs are retained.

The second attempt at `fa9facf3` passed release-correctness again, but the newly
reachable protocol test triggered Clippy's assertion-on-constant lint. The
Search-implies-JSON assertion now runs in a `const` block, preserving the
dependency requirement as a compile-time assertion. No lint is disabled.

The inherited CI selected only the TCP and EmbeddedCommands test binaries for
reduced builds, so it did not run the new standalone `json_capability` and
`search_capability` tests in that configuration. Three explicit gates now cover
native persistence without defaults, both JSON/Search disabled with the other
capabilities retained, and JSON enabled without Search. This is an added test
scope; these gates are pending execution until their actual workflow results
are recorded. Full-to-reduced-to-full process handoff remains a separate gate.
