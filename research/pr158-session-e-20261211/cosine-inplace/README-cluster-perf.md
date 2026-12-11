# Session E: incremental in-place three-primary cosine performance panel

This panel compares the exact scalar query-norm baseline
`5699fc94e7710cb2545d1ae94d2f4383583ff3f3` (tree `d05e67f35b9c7b5ce5c1282b85b9b94fae2ecf79`) against its sole-child in-place candidate
`8aa3052c902ba23257fcc59b21bb217742c8c6cc` (tree `5da5ff82ad607e01e3f4b5200bdfd93af3a2825f`).
It reuses the two original Hash cases and all protocols from immutable
`55bae966ce097f0d35f251edc27768e65172ee9f` without changing windows, schedules, CPU
accounting, controls, A/A limits or stop rules. Preparation is Python-only:
no compiler, product process, socket or performance observation is run here.

The original scalar-source run48795292195 failed the cross-node A/A gate.
That remains prior-source evidence, and its A/B benefit cannot be inferred.
This different incremental source pair is not a retry of that scalar-source
comparison, and no control parameter is adjusted to its observed failure.
Normal CI48799029890 for exact8aa completed successfully before publication;
the actual receipt is in `source-ci-prerequisite.json`. The separate optimized
eleven-test gate remains required. There is no measured in-place benefit.

These files live beside `cosine_study.py`, `cosine_plans.py`,
`cosine_cluster.py`, and the unchanged pinned helper archive in
`research/pr158-session-e-20261211/cosine-inplace`. The independent
`cosine-inplace-cluster-perf` job depends on `cosine-inplace-semantics` and
consumes the same exact successful O3 receipt as the 22-cell job. Artifact and
output directory names are separate from the original scalar study.

## Frozen source and build contract

The existing `cosine_study.freeze` copies and verifies the 16 unchanged helper
files from its SHA-pinned archive. This panel adds its own source receipts. It
uses the unchanged `ci_study.Study.build`, worktree handling, compiler/feature
checks, dependency freezing, and linker. The builder's existing contract
requires a driver; the unchanged service driver is linked and retained but is
not executed by this panel. No frozen helper is edited.

Both versions use Rust 1.100.0, opt-level 3, LTO off, debug 0, codegen-units 128,
and two build jobs. The exact core closure is fixed-clock, json, key-watch,
persistence, probabilistic, search, timeseries, vector; the exact server closure
is default, probabilistic, sentinel, timeseries, vector. Cargo JSON receipts,
all source hashes before/after build, immutable executable hashes, compiler
identity, and running `/proc/PID/exe` identity are retained.

Immediately after each unchanged build, the sibling study's
`verify_product_build` checks the actual verbose rustc invocation for the core,
server library, and server executable: compiler path, production/test mode,
opt-level, LTO, codegen units, debug level, overflow checks, and exact features.
The separate `actual-product-profile.json` receipt is required before any
preflight. It does not change or relabel the original builder manifest.

The optimized semantic receipt must identify exactly the candidate commit and
tree, this build profile, the eight core features, test mode, and all six
cosine plus five inherited vector-selection test names. The normal product CI
having passed its unoptimized tests is not a substitute for this receipt.

## Fixed panel

| Case | Primaries | Documents per primary | Dimension | Metric / precision | K |
| --- | --- | --- | --- | --- | --- |
| cluster-hash-cosine-d16 | 3 | 1,024 | 16 | Cosine / Float32 | 10 |
| cluster-hash-cosine-d256 | 3 | 256 | 256 | Cosine / Float32 | 10 |

All three primaries are real independent server processes on one isolated
Linux runner, with distinct assigned cluster slots and the existing verified
Search topology. They run in memory mode. Every document has one Hash vector.
The eight deterministic query vectors and every document coordinate are +1 or
-1. Norms are exactly 4 or 16, respectively. Distances are exactly twice the
integer disagreement count divided by dimension, giving an independent dyadic
oracle without tolerance or shared product distance code.

Consecutive insertion pairs have identical vectors and reversed physical key
order. The independent routing model first takes each primary's prefix ordered
by distance, insertion sequence, and key, then merges by distance and key and
takes global K. This retains the existing observable local-prefix behavior.
Expected full typed RESP2 frames include the total, every key, field shape,
distance field name, exact decimal bytes, and order. Every timed query compares
the entire typed frame. Extra fields, extra rows, errors, or wrong distance bytes
fail the window. The frozen binary-safe wire parser is unchanged.

Both source versions and both cases complete independent fresh-cluster
preflights before any AA timing. Each checks all eight queries at each of three
coordinators. A timed window also runs that same 24-query check and one fixed
24-query warm cycle before taking its initial resource snapshot. Query and
coordinator cycles have lengths eight and three, respectively.

AA uses four pairs of identical baseline binaries per case, then AB uses four
pairs per case. Every window is five seconds nominal, with actual elapsed time
used for throughput. Pair direction alternates using the unchanged schedule
helper. The fixed 32 timed windows total 160 nominal seconds. No observation is
trimmed, selected, repeated, or corrected by subtracting AA drift. Four separate
preflight clusters plus 32 timed clusters make 36 fresh clusters.

Each child window owns its three servers, connections, trace, and output
directory. It completes an `ExitStack` cleanup that terminates and joins all
primaries before writing a successful final result. The parent waits for that
child command, requires all cleanup receipts, and only then starts another
window. A timeout kills the owned command's process group through the unchanged
command helper; that run fails and cannot enter the summary. The panel never
starts overlapping non-idle product workloads. Ordinary background cluster
maintenance remains active and is included in the resource measurements.

## Gates and budget

All AA cases must pass the original median paired-ratio bounds:

- Throughput: 0.95–1.05.
- Sum of all three server CPU costs per operation: 0.95–1.05.
- P99 upper histogram bound: 0.85–1.15.

An additional server-plus-client CPU ratio must be 0.95–1.05. Any failed AA
metric stops the entire panel before any AB window. There is no automatic retry
or parameter adjustment. AB completion only means complete verified paired
data; it is not an automatic improvement verdict.

The study has a fixed 3,120-second (52-minute) wall budget and a 55-minute job
timeout. Each build is capped at 660 seconds, each link at 180 seconds, and each
fresh-cluster window at 75 seconds. The global remaining budget also caps every
command. Fixed remaining-budget reserves are 1,500 seconds before the four
source/case preflights, 1,200 before AA, and 600 before AB. These are fail-closed
admission reserves, not a guarantee that a slow runner can finish. Exhaustion
preserves all partial evidence and stops; it does not authorize another run.

## Resource and latency meaning

Every completed timed window contains:

- Verified operation count, actual interval, per-coordinator query counts,
  throughput, sparse raw histogram buckets, and sample P99 lower/upper bounds.
- CPU tick snapshots for each of three primary processes and the Python client,
  their individual costs, server sum, client cost, and combined cost. Process
  start times prove the before/after counters refer to the same process. The
  observed Linux tick frequency and conservative two-snapshot quantization
  resolutions are recorded, not hidden.
- Before/after RSS and PSS for every process, each server, server sums, client,
  and combined sums. These are resident snapshots, not peaks; summing RSS
  counts shared resident pages more than once. Raw snapshot time spans expose
  the fact that process counters are read serially around the timed interval.
- Host CPU snapshots and the cluster topology, executable identity, setup
  trace, immutable plan receipt, and joined-process cleanup receipt.

The Python client makes one sequential request at a time. Its latency includes
request encoding, the complete socket exchange, typed parsing, and full response
comparison. Histogram insertion and loop bookkeeping also consume interval time
and client CPU. A client bottleneck may conceal an engine improvement; the panel
does not estimate saturated throughput or subtract client costs from latency.
No per-query disk tracing enters the timed loop. Setup/preflight responses are
traced, and any timed mismatch preserves the actual and expected full frames.

The histogram uses the existing service driver's geometry and is independently
reparsed with the unchanged measurement parser. Every raw bucket count must sum
to the measured operation count. The fixed 10,000-operation sample floor is
reported per window. Below it, the result cannot support a stable tail-latency
improvement claim. Passing the floor is not a confidence guarantee.

Cross-node bytes are explicitly unavailable: the frozen observer has no
peer-only byte counter, and shared network-namespace totals cannot distinguish
peer RPCs, client traffic, and gossip. No synthetic byte estimate is reported.
This panel measures three processes on loopback; it does not characterize a
remote-machine network, multiple concurrent clients, persistence/restarts,
JSON/HNSW cluster performance, or other vector precisions.

## Preparation-only commands

From a preparation directory separate from the source repository:

```sh
python3 cosine_cluster_perf.py \
  --repo /absolute/path/to/nazo-state \
  --cosine-harness /absolute/path/to/cosine-inplace-harness-prep \
  --output /absolute/path/to/new-inplace-cluster-plan \
  --plan-only
python3 cosine_cluster_perf_checks.py --frozen-harness /absolute/path/to/new-inplace-cluster-plan/harness
```

These commands validate fixture, exact response representation, histogram,
resource aggregation, fixed schedule, and AA rejection behavior using Python
only. They do not launch the product, access sockets, build Rust, or produce
performance measurements. Remove `--plan-only` only in the isolated declared CI
job with the exact optimized semantic gate receipt.
