# Session F private replication binding gate

This harness compares immutable common ownership/resource oracles. Both parent
and candidate must pass; no expected parent failure is required or accepted.
The experiment establishes scoped correctness and mechanical allocation/layout
observations. It makes no throughput or tail-latency claim.

## Frozen plan supplied by the source owner

`plan.json` is supplied by root F after the common oracle and product commits
exist. The tool does not invent or rewrite those identities. Required fields:

- `parent`: immutable 40-digit commit; `candidate`: immutable commit or `HEAD`,
  resolved once from the checked-out workflow's native Git objects.
- `oracle_files`: files already byte-identical in both immutable commits.
- `production_delta`: exact whitelist of changed production/source inputs,
  disjoint from the oracle files. Each original source manifest and clean
  worktree must pass before compilation; no oracle overlay occurs.
- `cases`: fully qualified test names. `parent` may be omitted or `pass`.
  `features` optionally selects `all` and/or `replication`; omission means both.
  A resource case supplies `receipt_marker` (the common resource oracle uses
  `F_BINDING_METRICS_JSON`) and optional `receipt_schema` equal to
  `pr158-follower-binding-metrics-v1`. Each configuration requires exactly one
  such common resource case, retaining its complete original JSON object.
- `minimum_replication_tests`: positive counts keyed by `all` and `replication`;
  `minimum_cluster_tests`: a positive count for all-feature runs. Actual
  `--list` names/counts remain authoritative and regression must run every
  matching test without ignored tests, regardless of these minimum floors.
- `resource_policy`: the exact `RESOURCE_POLICY` object in `run_gate.py`, frozen
  before actual execution. The runner rejects a weakened or different policy.

## Mechanical resource acceptance

Both source arms must satisfy complete allocator event/layout accounting and
the expected shared/Weak lifecycle. `initialize` and `cold_construct_drop` each
require `metrics_complete=true`, `dropped_events=0`; their signed live values
must equal requested minus released bytes and allocations minus deallocations.
Successful reallocations account for both the old released and new requested
layout. Per-layout totals must agree with the complete phase totals. Shared
strong counts and drop counts must equal one, and the three disappearance
observations must be true. Weak counts are recorded without a fixed value.

The candidate's actual `Follower` size must not grow. Actual initialize
allocations must be parent two, candidate zero, with no reallocations and zero
candidate live bytes/allocations. Across complete cold construct/drop, the
candidate must make exactly two fewer allocations, request no more total bytes
and add no reallocations; both arms must end with zero live bytes/allocations.
Every measurement-owned Weak probe must be released within that cold scope.
The common oracle runs the cold scope first; the harness does not add warmup or
exclude first-use allocations. Lost events, caches or retained probe headers
that violate the frozen policy fail with their original records intact.
The precise cold scope is the test `Source<true>`, `Memory::new(1)`,
`Waiters::default`, initialization and their complete drop. It does not execute
`runtime::bind` or public CLI startup; the original JSON retains that boundary.

`resource-comparison.json` contains the measured pair and the exact policy. No
requested byte count is derived from a static claim that two boxes exist.
Allocator request layouts are not RSS, CPU time, throughput or P99 measurements.
The synthetic controls include structurally valid but larger/lossier/shifted
resource models and a retained Weak-header model that the policy must reject.

## Matrix and identities

The three isolated jobs are all features/O0, all features/O3, and
`--no-default-features --features replication`/O3. Every mode uses Rust 1.100.0,
LTO off, debuginfo zero and 128 codegen units. Each arm starts with an absent,
independent Cargo target. Every workspace artifact must report `fresh:false`.
The actual server libtest compiler command, Cargo profile/feature closure,
complete raw logs, immutable source inventory and actual ELF identity are saved.

The same selected exact common tests run in both arms. Candidate runs all
`replication::` tests and, only in all-feature mode, all `cluster::` tests. The
last filter follows libtest's substring semantics and includes names such as
`search_cluster::`. Exact/regression passed and filtered counts must agree with
the actual executable's complete nonzero `--list` result. Compilation failures,
unknown Cargo stdout, malformed JSON, timeouts, skipped tests and zero hits fail.
Explicit Cargo `[crate semantic-version] ` script lines are retained separately;
arbitrary non-JSON output is never silently skipped.

Local checks use only Python and tiny temporary Git fixtures:

```sh
python3 -B -m unittest discover -s tools/research/pr158_session_f_replication_binding -p 'test_*.py' -v
python3 -B tools/research/pr158_session_f_replication_binding/run_gate.py --plan tools/research/pr158_session_f_replication_binding/plan.json --features all --profile debug --validate-plan
```

Real execution refuses non-Linux or non-GitHub-Actions environments. The new
workflow's push activation marker is `[run f-repl-binding]`; root F owns final
review, source/plan publication and any activation. Ordinary tool preparation
does not trigger a run.

## Retention and failure boundaries

Each matrix artifact includes hidden files, `preflight/`, all `out/` evidence,
and actual test binaries under `out/elf/`. Only the original source worktrees
and Cargo targets (`out/sources/`, `out/target/`) are excluded. Actual ELF bytes
remain in the published Actions artifacts for 90 days.

A separate job directly downloads the exact run/attempt artifacts, records
their published IDs/archive digests and validates each available original file
inventory. It preserves every non-ELF byte and all ELF identities with native
Git on `research/pr158-session-f-replication-binding-evidence-20261211`. Nested
`meta/sources` identity receipts are valid evidence and remain intact. Missing
inventories from early failures are disclosed, never treated as acceptance.

Raw files use `raw/** -text`; after commit, every retained Git blob is rehashed
against its downloaded SHA-256 before a normal fast-forward push. The job
fetches `origin/main` before manifest freeze. It never pushes main, the product
branch or PR #158. First failures and partial records remain unchanged.
Preflight and gate wrappers retain their own stdout/stderr even when an inner
command fails before a normal result exists. Native blob verification accepts
only repository-relative destinations.

## Independently reviewed execution authorization

2026-12-11T17:19:49.053927+00:00 — Session F verified registration ec8b6621d0534e596444a6db5f060dc0810b92c3 / tree e4becf9d362e4ce218081583fcea6684a1a64aec by native Git. The unchanged plan compares 9ce9715c08311171f75e078337aa11da04f208b6 and fb9277d0300a060c3fd534ba13a69d37984d43c9 with all ten common oracles, the three declared configurations, exact source/build/ELF proofs and the frozen measured-resource policy. This authorizes the first real execution; no product correctness, allocation or layout result is claimed before observations.

## Local continuation (2026-12-12)

The original six build arms stopped before any test because the common snapshot
oracle compared `Option<Vec<u8>>` with `Option<Cow<[u8]>>`. The old run and its
failure receipts remain at run 48835058102 / evidence commit aecec671. The new
common parent `a3a4030c4e9d520e42107cfdc7b59432741e3c10` compares borrowed byte
slices; candidate `8749d9d1a95a1588827ef893b97bf93b8d6a674f` carries the unchanged
production leaf. Only the two source references in `plan.json` changed. No test,
resource policy, build profile or threshold was removed or weakened.

`run_local.py` reuses the unchanged gate's Cargo JSON/compiler validation, exact
case list, libtest counts, candidate replication/cluster regressions and complete
resource receipt comparison. It identifies itself as `local-linux` and refuses a
GitHub Actions identity. The old CI-only `execute` function is not modified or
called. The shared lock must already exist with inode 265119; the tool takes an
exclusive nonblocking lease and pins all build/test descendants to CPUs 6–8 with
at most two Cargo jobs. Every configuration uses fresh independent targets.

Point it at the already materialized immutable common/product worktrees, a
Rust 1.100.0 `bin` directory and a new results directory outside both worktrees:

```sh
python3 -B tools/research/pr158_session_f_replication_binding/run_local.py \
  --parent-source /absolute/path/nazo-state-f-binding-common \
  --candidate-source /absolute/path/nazo-state-f-binding-product \
  --toolchain-bin /absolute/path/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin \
  --features all --profile debug --output /absolute/path/results/all-debug
```

The remaining frozen configurations are `all/optimized` and
`replication/optimized`, each with a separate new output directory. Source
receipts verify all 601 materialized build-input files against each immutable
manifest and verify the full Git pair has only the declared production leaf and
manifest delta. Historical evidence blobs are excluded explicitly; this is not
an assertion that the old all-files CI manifest procedure ran locally. ELFs stay
in their original targets, command logs stay in the result directory, and no
copy/archive/upload or remote mutation is performed. The single-line fix and
local runner preparation alone do not establish product acceptance.

### Outer/child stream correction after the first local O0 run

The actual all/debug regression exited 0 with 34 named outer tests passing.
Its existing bounded failover tests copied two successful 1-test child reports
to stderr. Concatenating stdout and stderr wrongly counted three summaries.
The reader now checks the unique outer stdout summary plus every selected name
and its final `ok`. It separately requires each stderr libtest report to belong
to a selected, successful bounded failover child with real schedule/completion
markers. Unknown, missing, failed, duplicated or timed-out child reports remain
errors; child test counts are never added to the outer total.

`audit_local.py RESULT_ROOT` applies that reader to existing command/log files
without building or executing product code. It preserves original results,
binds the child wrapper to the compiled-source receipt, rechecks all exact
names and resource JSON, and writes only `corrected-audit.json`. The first
all/debug audit proved 20 exact passes plus candidate replication 34/34 and
cluster 82/82, but the unchanged resource policy still failed: both cold scopes
ended with four live allocations / 280 requested-layout bytes rather than zero.
The observed initialize 2→0 allocations and Follower 184→176 bytes do not make
the full resource gate pass, identify those retained allocations, or prove RSS,
throughput, CPU or P99 gains. No original product run was repeated.
