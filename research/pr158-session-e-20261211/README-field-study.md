# Independent serial field-storage CI study

`field_study.py` is a small entry point over `ci_study.Study`. It reuses the
existing command supervision, exact Cargo artifact selection, immutable
dependency/ELF freeze, process-group timeouts, shared source worktree and paired
runner. It does not duplicate the build executor or resume an earlier study.

This checkpoint has **not built or measured the product locally**. Plan-only and
synthetic accounting checks are preparation, not correctness or performance
results. The driver itself is documented in `README-fields.md`.

## Frozen versions and common build

| Role | Exact commit | Exact tree | Required parent |
|---|---|---|---|
| Baseline | `3207c15d75d926846fde6d3e368d4de81a4dca3d` | `c91a238e945668baa3a291efc6ee47609bcacc4b` | Original frozen baseline |
| Box layout ancestor | `691a6d3d994041728e4b0f8ba3968b62448ce457` | `4f3e829ed2a890589f9eda577b12cfc05066e041` | Baseline above |
| Measured Box candidate | `db0c68e76888dfab9f7cb15ba19e027f4bb81852` | `8c823ca58e50cd636ca35646c6ded9a233256c8d` | Box layout ancestor above |

Only baseline and the final candidate are built. Before the candidate build,
the entry point verifies both exact parent links and tree identities. It also
records the complete ancestor-to-candidate diff and checks its four declared
test/documentation/manifest paths. It never assumes that `db0c68e…` is a direct
baseline child. Missing objects are fetched by exact SHA, not a branch tip.

Both versions compile serially in the **same absolute owned detached source
directory**, `output/worktrees/source`, with a private shared Cargo target.
The previous server, dependency closure and every selected driver are frozen
before a clean detached checkout changes this directory. No force/reset is
used. Complete tracked-source hashes and empty dirty status are captured before
and after each build. The original study checkout is not used for building or
modified by the executor.

The profile remains Rust/Cargo 1.100.0, O3, LTO off, debug 0, CGU 128, jobs 2.
Actual Cargo artifact features must exactly match the existing baseline union:

```text
core:   fixed-clock json key-watch persistence probabilistic search timeseries vector
server: default probabilistic sentinel timeseries vector
```

The selected drivers are `native`, `service`, and `field`. They are linked from
the exact Cargo JSON and immutable dependency copies. Default driver selection
in the generic helper/executor remains `native`, `json`, `service`; this study
selects its own explicit set. Mutable target files are copied before CAS hard
links are made between owned frozen copies. No mutable-target inode is used as
a frozen dependency. Source, library, ELF, compiler, feature/profile, process
and host receipts remain in the output.

## Predeclared matrix

All field cases use dimension 4, FLAT FLOAT64 squared L2 and an additional TAG
field. JSON has two vectors per vector field. There is no Cartesian sweep.

| Panel | Source | Documents | Vector field counts |
|---|---|---:|---|
| Query | HASH | 4096 | 0, 1, 9, 11, 64 |
| Query | JSON | 512 | 1, 11 |
| Refresh | HASH | 128 | 1, 9, 11, 64 |
| Refresh | JSON | 64 | 1, 11 |
| Rebuild | HASH | 64 | 1, 11, 64 |
| Rebuild | JSON | 64 | 1, 11, 64 |

Every panel also includes the original Native, Embedded and single-connection
P1 TCP changed-value plain KV controls. This gives 10 / 9 / 9 cases. The shared
RESP plan generator constructs all expected bytes; no timing result replaces
functional comparisons. Native KV keeps its own complete readback oracle.

Each frozen build first runs 25 finite 1 ms preflight cases through two aliases
of that same binary set. Twenty-two field cases use only 3 documents and
dimension 4: both sources, query field counts 0/1/2/9/11/64/1023, and
refresh/rebuild field counts 0/1023. Three plain KV controls complete the set;
Native preflight uses 17 keys. The 1023-field schema is **correctness-only** and
never enters a paired performance panel. Preflight elapsed times have no
performance interpretation.

The baseline's six-case early A/A covers HASH and JSON query, HASH refresh and
all three plain KV surfaces. It must pass before candidate construction begins.
After candidate freeze/preflight, the query, refresh and rebuild panels run in
that order, each with its own complete baseline A/A immediately before A/B.

## Gates and statistical limits

Default A/A is 3 paired repetitions, 1,000 ms per run; 4 pairs can be declared
with `--aa-pairs 4`. Default A/B is 4 paired repetitions, 1,500 ms per run.
`--ab-pairs` permits an even count of at least four. Existing alternating
`(repetition + case_offset)` scheduling is reused, preserving equal AB/BA
orders. All observations and all pairs remain in the statistics.

The original inclusive A/A median-of-paired-ratios gates are unchanged:

| Metric | Allowed second-alias / first-alias median |
|---|---:|
| Throughput | 0.95–1.05 |
| CPU per operation | 0.95–1.05 |
| P99 histogram upper bound | 0.85–1.15 |

Any failed case or metric stops the job before further A/B or candidate work.
Missing runs, failed response/done validation, a wrong schedule, zero CPU or
other invalid measurements remain failures. There is no automatic retry,
threshold relaxation, case omission, or subtraction of A/A drift.

The field driver's predeclared 10,000-operation minimum is checked separately
for **every** paired run. Below it, P99 stays in the raw observations and is
classified **diagnostic only**; it cannot support a stable tail improvement.
The original A/A P99 gate still applies even to that descriptive sample. Low
count does not waive a failed validity gate. Other metrics remain available,
and no automatic winner is declared. Meeting the minimum is not a confidence
interval or proof of a stable distribution. Field-round coverage is checked
against the completed operation count and retained, without dropping partially
completed rounds or claiming they represent uniform field coverage.

## What the measured costs include

Query timings include the independent integer distance-model scan and **full
sort**, all public query work, returned-hit/projection validation and digest.
Refresh additionally includes real whole-source serialization/mutation, index
refresh, complete changed-source validation and the follow-up queries. Rebuild
includes dropping the entire active `SearchIndex` and constructing/refilling a
fresh one. Rebuild uses the existing committed catalog and source snapshot;
it does not measure service `FT.DROP/CREATE` or recovery.

CPU and throughput therefore describe the complete verified public workload.
They must not be labeled as vector-container lookup/allocation cost alone.
Histogram/timer bookkeeping is included in elapsed throughput; external CPU
also includes bounded barrier/reporting work. No oracle cost is estimated and
subtracted. TCP CPU remains the server-process scope, with separate load
generator CPU/RSS/PSS retained by the shared runner.

The summary reports **ready RSS/PSS pairs separately** from the usual
end-of-measurement RSS/PSS. Ready occurs after an identical deterministic seed,
complete finite validation and warmup. Paired field runs must have identical
initial model/verified-response digests. Ready is still whole-process memory:
source/catalog/index, oracle/histogram, transient allocations retained by the
allocator, and runtime state are all included.

At the measured barrier a faster candidate may have completed more refreshes
or rebuilds. Each role retains its operation count, ready/measured model digest,
independently calculated phase populations, source-input byte count, rotation
coverage and detailed operation counts. Measured memory is not normalized to
the same number of mutations or treated as index-only bytes. Different phase
states and allocator histories remain visible in the evidence.

## Running and retaining evidence

```bash
python3 research/pr158-session-e-20261211/field_study.py \
  --repo "$GITHUB_WORKSPACE" \
  --output "$RUNNER_TEMP/pr158-session-e-field-study" \
  --cargo "$(rustup which --toolchain 1.100.0 cargo)" \
  --rustc "$(rustup which --toolchain 1.100.0 rustc)"
```

`--plan-only` writes the declaration, frozen harness, exact small KV plan and
resolved case list without starting any subprocess, compiler, server or driver.
Use a new output directory. Nothing is resumed or automatically deleted.

Default requested performance intervals total **540 seconds**: 36 for early
A/A, 168 for the three panel A/A gates, and 336 for A/B. Initialization, complete
per-run pre/post validation, compilation, copying and reporting add to this.
The script keeps the existing 3,120-second total budget, with 660 seconds per
build, 180 per link and 600 per panel. A 55-minute containing Actions job is a
budget target, not a claim that cold compilation or shared-host load will fit.
All owned command groups and children are terminated on timeout; no unrelated
processes are selected. Failure artifacts are preserved without case shrinking.

Output paths follow `README-ci.md`: `declaration.json`, `result.json`,
`harness-manifest.json`, `resolved-cases.json`, `plans`, `configs`,
`commands/*/{command.json,result.json,stdout,stderr}`, per-build source/Cargo/
driver manifests, and `runs/*/{identity.json,runs.jsonl,paired-summary.json,logs}`.
This entry also writes `lineage.json` and the complete recorded followup diff.
The field summaries retain ready-memory and state/sample annotations.

Always upload text evidence on failure. Owned `private-target`, worktree,
dependency CAS/copies and executable files may be excluded from the first
artifact to avoid gigabyte uploads; their identities remain in the manifests.
Do not omit extensionless command `stdout`/`stderr` files. Frozen artifacts
remain independently present on the runner while the study runs.

This is a bounded shape study with public operation, sustained-update,
reconstruction and plain-storage controls. It does not establish broad Box
benefits, persistence correctness, new TCP Search equivalence, or cross-node
query correctness. Those remain separate verified gates and studies.


## First executable workflow declaration

Before any field-study benchmark has executed, the first published workflow
selects the already supported `--aa-pairs 4` option, keeping A/B at four pairs.
This gives each case equal AB/BA order counts in both phases. The original
script default of three A/A pairs is unchanged. Actual pure timed intervals
for this invocation are 608 seconds, including the six-case early A/A,
rather than the 540-second three-pair default described above. All original
case lists, durations, strict metric gates and stop rules remain unchanged.
There is no runtime-dependent choice or retry of the pair count.

The first workflow builds only exact baseline3207 and candidate db0 on one
independent runner; all work within that runner is serial. It uses the actual
Rust1.100 compiler paths returned by rustup which, a 55-minute job timeout and
a 52-minute supervisor budget. Every completed observation and failure is
uploaded. A source/plan-only check does not claim a successful field-driver
compile, a passed preflight, a performance result or a Pareto improvement.
