# Session F — serial capability correctness harness

This bundle is **prepared statically, not a runtime pass**. It adds no product
changes, does not replace the repository's workspace all-features/Clippy gates,
and does not create another feature-union fixture. Source tests and the fixture
come from the integrated product tree. Only `--execute` invokes Cargo or servers.

## Installation and invocation

Copy `run_capability_ci.py`, `capability_probe.py`, `static_checks.py`,
`matrix.json`, this README and `a-7617163408.json` into
`tools/research/pr158_session_f_capabilities/` on the final integration branch.
The installed `.github/workflows/pr158-session-f-capabilities.yml` also runs on pushes to
`research/pr158-session-f-capabilities-20261211`; a push uses its exact `github.sha`.
Commit the merged source, normalized fixture lockfile and harness together.
The root Session F agent owns integration, commits and pushes. Optional manual workflow
dispatch retains the explicit source SHA interface; this environment starts runs by a dedicated branch push.

Dispatch **PR158 F serial capability correctness** with `source_sha` set to the
full integration commit. The workflow checks out that exact SHA, runs one job
with no parallel matrix, uses two compiler jobs, and retains partial evidence
on failure. `require_e_features=false` is correct for the current F-only tree:
the two service Search/JSON containment cells explicitly report
`not-applicable-feature-not-exposed`. Set it true only after E's actual service
features have been integrated; absence then fails preflight.

Static preparation, with no Cargo or server process:

```bash
PYTHONDONTWRITEBYTECODE=1 python3 tools/research/pr158_session_f_capabilities/static_checks.py
PYTHONDONTWRITEBYTECODE=1 python3 tools/research/pr158_session_f_capabilities/run_capability_ci.py \
  --repo /absolute/clean-checkout \
  --output /absolute/new-plan-directory
```

Actual execution after review and commit:

```bash
PYTHONDONTWRITEBYTECODE=1 python3 tools/research/pr158_session_f_capabilities/run_capability_ci.py \
  --repo /absolute/clean-checkout \
  --output /absolute/new-evidence-directory \
  --target /absolute/separate-target-directory \
  --expected-sha FULL_40_CHARACTER_COMMIT_SHA \
  --jobs 2 --deadline-seconds 9000 --execute
```

Output must be new/empty, and both target and output must be outside the source
checkout and outside each other. The runtime rejects any dirty source tree,
checks identity again between cells, locks its target directory, and never
overwrites earlier evidence. It fetches each root/fixture lock with `--locked`,
then builds and queries metadata using `--locked --offline`. `--offline` skips
the initial fetch when dependencies are already present. The harness never
normalizes or repairs a lockfile during the study.

## Matrix and real contracts

The declarative matrix contains 16 cells: 14 required cells in the current
F-only tree and 2 conditional E containment cells. Every Rust selector includes
its actual source file and exact name. Preflight checks source names; runtime
requires the exact compiled test to appear in `--list` and to report **one
passed, zero failed, zero ignored** after execution. A zero-match exit status
does not count as coverage.

| Cells | Required behavior and evidence |
| --- | --- |
| `core-no-default`, `core-replication` | The same ordinary active/lazy expiry, pause, IDMP maintenance, local publication and native type identity controls; core-on also exercises actual replica policy through references, Arc and keyspace. |
| `core-local-recovery` | Replication absent with fixed-clock/key-watch: native WAL/checkpoint reopen, torn-tail atomicity, expiry predecessor identity, publication and durable collection cleanup. |
| `core-replication-durable` | The existing new native policy oracle exercises Write/Sync/PublishFirst delegates and reopen with replica policy enabled. |
| `server-no-default` | Distribution control/catalog absence, standalone WAIT, local Lua/native WAL semantics, local pubsub, cold snapshot recovery, durable collection/database recovery and pause. |
| `server-replication-only` | Service/core replication enabled while Cluster/Sentinel stay absent; actual worker exit/unwind/spawn failure and admitted-write role-change controls. |
| `server-cluster` | Selecting only Cluster must enable service and core Replication. Existing configuration publication/routing and slot epoch tests run, followed by a local single-primary Cluster startup/slot/data probe. |
| `server-sentinel-only` | Sentinel catalog, mode and persisted identity remain available while service/core Replication and Cluster are absent. |
| `server-vector-only`, `server-timeseries-only`, `server-probabilistic-only`, `server-local-modules` | Existing TCP/direct/EXEC/Lua and embedded Memory/Write/Sync capability tests run with distributed features absent. No assumption that an unrelated module implicitly enables replication is accepted. |
| `server-timeseries-only` additional probes | New two-real-node Explicit topology success oracle for TS.MGET/TS.MRANGE without Cluster, plus the unchanged existing bounded stalled-shard/deadline/reuse oracle. |
| `server-search-if-exposed`, `server-json-if-exposed` | Conditional F/E feature-containment checks. These do not claim to replace E's Search/JSON implementation tests. Missing declarations are recorded explicitly unless `--require-e-features` is set. |
| `feature-union-positive` | The shared independent Cargo fixture enables core Replication but no service features. Two real tests check native replica policy, invisible/rejected service controls, WAIT0, local Lua/pubsub and Write/Sync reopen. |
| `core-api-absent` | After the positive fixture passed, the same fixture with defaults disabled must fail at the one top-level `native_set_replica_mode` call with E0599. |

The API-negative gate requires Cargo exit 101, exactly one compiler **error**,
the fixture package ID, E0599, the exact missing method, its primary source span,
and a failed `build-finished` record. The expected unused-import warning is
permitted. Dependency errors, another method/span, missing artifacts and other
build failures fail the cell. The harness clears inherited Rust warning-denial
flags; it never runs the negative fixture under `-D warnings`.

## Actual artifact and execution gates

Cargo JSON `compiler-artifact` rows, including fresh cache hits, are authoritative
for the executed feature union. The harness compares the **complete core and
service feature arrays** with the explicit manifest graph for that cell and
requires the real product artifacts to be present. Fixture metadata is also
checked, but metadata cannot substitute for a compiled artifact. Unexpected
service/core unification fails rather than silently shrinking a check.

All executable hashes and selected product files, complete feature arrays,
profiles, package IDs, actual command lines, source/lockfile hashes, toolchain
versions, original Cargo diagnostics, test listings and test logs are retained.
The correctness profile is explicit opt-level 0, debug info 0, assertions and
overflow checks enabled, codegen-units 128, no incremental compilation. It is
**not** a performance contract and supplies no throughput/P99 claim.

Each service cell builds and verifies its ordinary service executable before
running its integration tests and local probes. It runs those tests before the
next cell can replace the shared target/debug binary, and verifies the binary
hash again afterwards. Both the positive fixture and API-negative cell use the
same shared fixture from `tests/fixtures/replication_feature_union`.

Every external command has a per-step timeout and the study has a monotonic
deadline. The runner starts owned process groups, terminates descendants on
timeout/error, and rejects a step that returns with live owned descendants.
Servers bind only loopback addresses. The new probes retain stdout/stderr,
wire observations, topology, process receipts and failed assertions; the
unchanged TimeSeries async probe supplies its own JSONL observations and command
stdout/stderr. Its temporary internal server log has the original script's
lifetime. Python optimization is disabled so its existing assertions stay live.

`results.json` distinguishes `plan-only`, `running`, `failed`, `passed` and
conditional not-applicable cells. `runtime_coverage=true` is set only after all
required cells finish successfully. Any partial results remain readable on
failure. The workflow uploads the evidence tree, **not** the target directory;
it does not delete tested libraries or rewrite raw output.

## A/E interface and review limits

The saved primary instruction is
[A comment 7617163408](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7617163408),
created/updated 2026-12-11 10:16:55 UTC. Its accepted graph is core
`replication=[]` in core defaults, service
`replication=["nazo-state/replication"]`, `cluster=["replication"]`, and
`sentinel=[]`. The harness enforces those declarations and checks that local
Search/JSON/TimeSeries/persistence feature closures do not reverse-enable
Replication/Cluster. Core-off means the native setter is absent; no silent no-op
API is accepted.

The read-only inspected F tree retained the neutral recovery path
`persistence::recover -> Replay::enter -> rdb::install`, neutral replay checks in
Engine/Memory/Published scopes and memory admission, and replication-off
`runtime::sweep` with `db.sweep` and `memory.admit`. Existing cold RDB import and
native durable/predecessor tests cover actual local paths, but they are **not an
exhaustive proof** for deleting every Replay guard. Removing such a guard still
requires A's independent local recovery/physical-predecessor oracle and a
closed call-graph review. This bundle does not remove guards.

The remaining F/E merge interface is explicit: E gates `waiters.search.sweep`
with the service Search feature; `search_cluster::bind` is
`all(search,cluster)` after that feature exists. TimeSeries bind remains gated
only by TimeSeries; the two Explicit probes check that usable topology/RPC does
not acquire a Cluster dependency. The inspected F-only tree does not yet expose
service Search/JSON features, so it correctly has only the Cluster gate on its
Search cluster binding. This is a merge interface, not a claimed WIP defect.

The repository's existing `.github/workflows/ci.yml` owns workspace
all-features tests, all-targets/all-features Clippy with `-D warnings`, pure Rust
dependency audit, optimized/release/platform and fault-injection gates. Their
commands must still be present; their runtime status must be reviewed
separately. This F workflow does not fabricate a pass for inherited CI or claim
full distributed convergence from a finite feature matrix.

## Preparation evidence

`static_checks.py` has 27 stdlib-only harness controls. The static source plan
is stored separately as `static-plan-v2/`: it records exact inspected file
hashes and `runtime_coverage=false`. `manifest.json` binds this prepared bundle
to those static results and the shared core fixture provenance. No Cargo,
rustc, server, compilation or load test was launched during this preparation.
The final runtime source identity will be the exact reviewed integration SHA,
not the mutable preparation worktree.
