# Session E: serial paired CI study

`ci_study.py` prepares and executes one Linux x86-64 study on a single GitHub
Actions runner. It builds the frozen parent and four independent candidates,
freezes their executable/dependency identities, runs functional preflights, and
admits an A/B panel only after the corresponding baseline A/A panel passes.
The orchestration is prepared for review; this change itself does not provide
a completed CI build or performance result.

## Fixed source identities

| Role | Commit | Tree |
| --- | --- | --- |
| Parent | `3207c15d75d926846fde6d3e368d4de81a4dca3d` | `c91a238e945668baa3a291efc6ee47609bcacc4b` |
| KNN prefix selection | `1395340ae7d4c9235f27a489a42c68c9feec4766` | `1560c8fd012ad41a0f1f6000dc2d154400af66f4` |
| JSON selection | `7f65b24ea6a9fffc1456b3972470570995577a36` | `3d40300bdb2129abf56a0670b90286d96bae8337` |
| Vector row borrowing | `6b5c298a979587d078bf95f0b7fe62221c20964a` | `d7f7aa1b69dfe7a71b79f37dee6cc304b6b89f2a` |
| Search refresh boundary | `82be0d914b1e0bc52fde85115092fc92d6e21d09` | `0bd12c3b3b4b3a0130db355157331f60c312740c` |

Each candidate must have the parent above as its sole parent. No branch tip,
latest main, or shortened SHA is substituted. Missing objects are fetched by
full commit ID from `--remote` (default `origin`). The source checkout's branch
and worktree contents are not changed. The script owns one detached build
worktree at **`output/worktrees/source`**, initially added at the parent. Before
switching to each next exact SHA, it requires a complete unchanged-source
freeze receipt for the preceding version, rechecks its executable hashes, and
requires the owned source worktree to be completely clean. It then uses only
`git checkout --detach SHA`, without force or reset. The worktree is retained
on success and failure, and every role retains its own source-before/after
hash maps and commit/tree identities in `builds/ROLE`.

This fixed absolute source path is part of the experimental protocol. Separate
source directories would change Cargo path-package identity, rlib metadata and
symbol layout, introduce an attribution difference, and rebuild unrelated
workspace crates. Only the script-owned worktree is switched; the original
study checkout and other sessions' worktrees remain untouched.

## Invocation and job budget

Python 3.11 or later, Git, Rust/Cargo **1.100.0**, and an x86-64 Linux runner with
`/proc` process counters are required. Install the toolchain in the workflow;
the script does not install or change it. Resolve explicit executables with
`rustup which` or let the script do that lookup:

```bash
python3 research/pr158-session-e-20261211/ci_study.py \
  --repo "$GITHUB_WORKSPACE" \
  --output "$RUNNER_TEMP/pr158-session-e-study" \
  --cargo "$(rustup which --toolchain 1.100.0 cargo)" \
  --rustc "$(rustup which --toolchain 1.100.0 rustc)"
```

Use `--plan-only` with a different, new output directory to prepare the frozen
harness, exact RESP plans and declaration without invoking any subprocess,
build or experiment. It still constructs the full declared plan data and
independent expected responses.

Set the containing Actions job to **55 minutes**. The script's default
`--budget-seconds 3120` limits preparation/build/run work to 52 minutes, leaving an
upload margin. Individual defaults are 660 seconds per Cargo build, 180 seconds
per driver-link command and 480 seconds per panel. Finite cross-node correctness
has a 90-second alias budget and 180-second candidate budget. All commands record their
effective timeout and heartbeat progress. Budget exhaustion is a preserved
failure, not permission to truncate a panel or silently shrink a workload.

The declared 3-pair A/A and 4-pair A/B intervals total 630 seconds before
initialization, verification, compilation and copying. Cold dependency builds
and VM load can make the study exceed its budget; completing within 55 minutes
is a configuration target, not an asserted measurement. `--aa-pairs 4` is
supported. `--ab-pairs` must be even and at least four; increasing it consumes
the same fixed job budget.

The workflow should use one job, avoid a build/experiment matrix, and upload
evidence under `if: always()` even when this command exits nonzero. Preserve
`result.json`, declarations, manifests, `commands` stdout/stderr/receipts,
`configs`, `plans`, `harness`, `runs`, `correctness`, and build/driver/source
manifests and logs. The first workflow can exclude the owned source worktree, target, dependency
copies/CAS, and ELF files from upload to avoid gigabyte artifacts; their hashes
and exact provenance remain in the text evidence. Frozen dependencies and
executables still exist independently for the lifetime of this runner.
`private-target` is explicitly mutable scratch and is not evidence of a frozen
executable. No automatic cleanup, retry, or deletion of failed output occurs.

## Build identity and storage

All five Cargo builds use the default `nazo-state-server` binary, `--locked`,
jobs 2, opt-level 3, LTO off, debug 0 and 128 codegen units. Version checks fail
unless Cargo and rustc both identify 1.100.0. A script-owned private target is
shared serially to reuse compilation work, while every version compiles from
the same absolute source path. The environment overrides and
verbose Cargo stderr are saved alongside the exact Cargo JSON stream.

The Cargo JSON must contain one exact optimized core library, service library
and service executable, with debug assertions disabled. The actual core union
must equal these eight features:

```text
fixed-clock json key-watch persistence probabilistic search timeseries vector
```

The server feature union must equal `default probabilistic sentinel timeseries
vector`. This preserves the frozen full-capability baseline; feature-off
variants are not used to claim algorithmic improvements.

Immediately after a successful build, the server is copied out of the mutable
target. The dependency artifacts recorded by Cargo are copied into an owned,
content-addressed store. Per-build `deps` paths can hard-link those **already
copied immutable CAS files**. They never hard-link mutable target files. A
later candidate build therefore cannot overwrite the earlier snapshot even
when Cargo reuses the same artifact basename.

The frozen `build_drivers.py` is then invoked with the exact Cargo JSON,
`--dependency-directory` pointing at that version's frozen dependencies, and
`--drivers native json service`. Each of these three drivers is linked with
the same O3/LTO-off/debug-0/CGU-128 settings. Driver source, library and ELF
hashes are checked against the resulting manifest. The server and drivers are
made read-only executable files. Every build records commit/tree, complete
tracked-file SHA-256 maps before and after, empty dirty status, Cargo artifacts,
dependency mappings, compiler/profile/features, executable hashes and host
snapshots. Origin target paths are provenance fields; frozen paths are the
ones actually used for linking and experiments.

The exact harness source is copied once before any build. All versions use
that same copy for plan generation, linking and performance runs. The existing
`cluster_oracle.py` derives helper paths from its own repository location, so
its finite correctness stages execute the original unchanged study checkout.
Its source plus the complete nine-file helper/data import closure are hashed
before and after each invocation. A review copy of the oracle and source hash
receipts remain in the output; helper trees are not copied or modified.
`run.py --lock-path` points inside the output directory, so this
job does not rely on any `/workspace` path or another session's lock. The study
itself is sequential; at most one performance driver and its own TCP server run
at a time. The separate finite cluster stage owns three tiny local primaries,
with no concurrent performance run. A timed-out command's own process group is stopped, including its
driver/server or Cargo children; unrelated processes are never selected by
name.

## Functional preflight and validity gates

The parent is built first. A bounded 1 ms preflight uses the frozen drivers'
own independent response checks and ready/measured/completion protocol. It
includes Native Hash/JSON KNN, dense/sparse Vector (including eleven untimed
checks per fixture), Native changed-value SET/GET, JSON select/read/write,
Embedded JSON and four P1 TCP plans: thirteen small cases in total. No
preflight timing is included in paired performance summaries.

A six-case baseline A/A panel must then pass **before any candidate is built**.
It covers Native KNN, JSON, Vector and plain KV, Embedded JSON and TCP plain KV.
For each candidate, after its build and the same functional preflight, a second
baseline A/A panel covers that candidate's exact case list immediately before
its A/B panel. This does not prove host isolation, but avoids relying only on
a much earlier validity check before several builds.

Both A/A role aliases refer to byte-identical frozen baseline files. Defaults
are three paired repetitions at 1,000 ms per role/run; four pairs can be
predeclared with `--aa-pairs 4`. The role order alternates using the existing
runner schedule: `(repetition + case_offset) % 2`. For every case, compute the
median of the **paired** second-alias/first-alias ratios. All of these inclusive
gates must pass:

| Metric | Allowed median A/A ratio |
| --- | --- |
| Throughput | 0.95–1.05 |
| Process CPU per operation | 0.95–1.05 |
| P99 upper histogram bound | 0.85–1.15 |

One failed case or metric stops the entire remaining study. Missing runs,
failed response validation, zero/nonfinite values, or a schedule mismatch also
fail. All original outputs remain. There is no automatic rerun, case dropping,
threshold relaxation, or subtraction of measured A/A drift. CPU tick resolution
is retained with each pair so reviewers can assess quantization.

A/B defaults to four paired repetitions at 1,500 ms per role/run, with equal
AB and BA orders per case. Summaries show median paired **candidate/baseline**
ratios for throughput, CPU/op, P99, RSS and PSS, plus every pair and its order.
Throughput improves upward; cost/latency/memory improve downward. The summary
does not declare a winner from one metric, and four pairs do not establish a
universal performance guarantee. Raw driver stdout, stderr, histograms, process
counters and host counters remain in the run evidence. TCP CPU/op is explicitly
the **server process** scope. The load generator's CPU, RSS and PSS remain
separate fields and are retained per role/pair; they are not relabeled or added
to server CPU by this summary.

## Independent finite cross-node correctness

After parent preflight and early A/A pass, the original `cluster_oracle.py`
first compares the frozen parent against itself: RESP2, FLAT, Hash and JSON,
one parent and one candidate-labelled run. Each cluster has three local
primaries, two-dimensional vectors and nine documents per source; this is a
bounded correctness fixture without throughput loops.

After the KNN candidate is frozen and preflighted, the full finite gate runs
RESP2/RESP3 × Hash/JSON × FLAT/HNSW, with two parent runs and one candidate run.
The exact input ELF hashes and running `/proc/<pid>/exe` identities are retained
by the oracle. FLAT checks an independent FP32 local-then-coordinator oracle.
HNSW checks returned fields and observed equivalence/stability; it does not
claim exact ANN recall.

Alias failure means the cross-node fixture is not proved. Candidate failure
also remains unproved until its typed replies and ANN stability are reviewed.
Either skips **KNN A/A and A/B**, records the reason, and continues the JSON,
Vector and refresh studies. The final job exit stays nonzero with status
`incomplete_correctness`, so unrelated results are retained without a green
claim for the incomplete overall study. An A/A performance gate failure still
stops the entire remaining study, as declared above. No cluster result enters
performance statistics or changes the A/A thresholds.

## Output layout

| Path under `--output` | Contents | Upload in the first workflow |
| --- | --- | --- |
| `result.json`, `declaration.json`, `resolved-cases.json` | Study status, fixed protocol, all candidate/case selections | Yes |
| `harness-manifest.json`, `cluster-source-manifest.json`, `plans-manifest.json` | Exact source/plan identities and helper integrity fence | Yes |
| `harness/` | Frozen study/build/run/plan scripts, three driver sources, oracle review copy | Yes |
| `plans/`, `configs/` | Exact prepared request/expected-response pairs and role mappings | Yes |
| `commands/NNN-label/` | `command.json`, `stdout`, `stderr`, `result.json`; timeouts, exits, hashes | Yes, including extensionless stdout/stderr |
| `builds/ROLE/` | `manifest.json`, source-before/after maps, Cargo JSON/stderr, frozen server | Text/JSON/log files; exclude server ELF |
| `builds/ROLE/drivers/` | Three frozen ELFs, link logs, driver manifest or incomplete receipt | Text/JSON/log files; exclude `*-driver` ELF |
| `builds/ROLE/deps/`, `dependency-cas/` | Immutable dependency copies/CAS links | Exclude; hashes remain in build manifest |
| `runs/PANEL/` | `identity.json`, `runs.jsonl`, paired summary, complete driver logs | Yes |
| `correctness/cluster-parent-alias`, `correctness/cluster-knn` | Cluster manifests/comparisons, node logs/configuration, typed traces | JSON/log/text receipts; data directories may be excluded |
| `worktrees/source/`, `private-target/` | One owned detached source worktree and shared mutable compile cache | Exclude |

An incomplete command/build can leave only its partial receipts. Upload those
as they stand; absence of a success manifest is not a reason to omit failures.

## Predeclared representative panels

All panels include Native, Embedded and TCP plain KV controls. P1 means one
synchronous request/reply stream; it is not a pipeline-width experiment.

| Candidate | Cases | Capability cases beyond the three plain-KV controls |
| --- | ---: | --- |
| KNN | 10 | Native Hash `4096×16,k10`, Native Hash `2048×128,k10`, Native JSON `2048×16,k10`, Native Hash `1024×16,k1023` near-NK control; Embedded/TCP low-dimensional Hash, TCP multi-vector JSON |
| JSON | 9 | Native select/read/write at 128 rows; Embedded/TCP read; TCP write. The two write cases are retained negative controls. |
| Vector | 8 | Native dense `1024×16` and `1024×256`, Native sparse `1024×16`, Embedded/TCP TRUTH `1024×16`, all `k10` |
| Refresh | 6 | Embedded/TCP real indexed HSET followed by FT.SEARCH; TCP stable Hash KNN without indexed edits as a read-only control |

`plans.py` generates the public RESP plans and independently calculated full
expected responses. The existing Native and JSON drivers retain their own
independent field/value/ordering oracles. `refresh_plan.py` supplies the real
256-document mutation workload: each query follows a title transition, and the
complete numeric-id ordered match set is checked. Its unit remains one verified
command; divide command throughput by two for update/query pairs. Its mixed
command P99 is not a pair P99 or an isolated refresh timer.

The `tcp_pipeline` driver is deliberately not selected in this first protocol.
Its future integration needs a separately predeclared pipeline case list and
the same identity/gate rules. Destination-indexing and capability-closure
correctness are handled by their separate CI workflows; this study does not
repeat the large correctness suites or assert crash/recovery coverage. Its
cross-node claim is limited to the separate finite oracle scope above.

## First actual Actions attempt and parser correction

Run 48762245561, source d0d5199e72420cbad0025d996f3b7d86bac86d74,
completed the baseline optimized Cargo build in 275.996 seconds (exit 0).
The study then stopped while parsing verbose Cargo stdout: 182 tagged build-script
lines accompanied 189 valid Cargo messages. No driver, A/A or A/B ran.
Artifact 16509579204 was downloaded and checked against ZIP SHA256
`a2e309702fbbf62ea2de23e92e46fb9ba7aecf6121cd5b2f1b9e22fdfd8b96cb`.

The follow-up parser preserves the full original stream, recognizes only Cargo
`[crate version]` build-script lines alongside JSON, and separately records their
line numbers and contents. Malformed JSON, unrecognized stdout, non-object JSON
and messages lacking a reason remain errors. The retained first-run stream and
four rejection controls were actually parsed without compiling or running a
benchmark. Dataset, source refs, compiler/profile, A/A bounds and A/B order remain
unchanged. `cargo.jsonl` is the original verbose stream; the additional
`cargo-build-script-output.json` describes its non-JSON tagged lines.
