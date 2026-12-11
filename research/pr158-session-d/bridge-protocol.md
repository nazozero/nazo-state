# Session D: two independent Lua bridge studies

This is a prospective source protocol. It contains no actual build, correctness
execution, or performance results. Preserve all observations, including invalid
or adverse cells. Never combine the two studies' absolute measurements.

## Production identities and build contract

The metadata pair is fixed to parent
`646642035c36eba606498fa7ecc3f091f1c7af98` and candidate
`3275445c947e484031b6cca34f038b63c3541c50`. The arguments pair is fixed to parent
`a6fc6a162af3360e3ffa1af51d4d8ab959d6ecf7` and candidate
`da4ba03a734aa79ebba27f974d9ea5832514dad0`. Both references must be complete
commit SHAs; the workflow rejects other input before fetching or building.

Each study gets an independent hosted runner. Within it, source and target paths
are exactly the same for the two builds. Each role is frozen before the next
build. Rust/Cargo 1.100.0, O3, LTO off, debug 0, CGU128, and no incremental build
remain fixed. Cargo defaults and explicit sentinel/vector/timeseries/
probabilistic capabilities remain enabled. Actual Cargo features, runtime
dependency signatures, Cargo.lock, rustc argv, and executable hashes must match
the inherited comparison contract. The builder now accepts an explicit full
`--parent` SHA; the historical default remains available for older invocations.

The same complete driver, runner, analyzer, and startup probe are supplied to
both production roles. No source from a candidate's benchmark directory is
implicitly substituted for the common inputs.

Before any metadata timing, each role also builds both public metadata oracle
executables using the same release profile and requested feature string. Their
actual artifact features/codegen are checked. Their exact test inventories must
contain the declared single metadata test per target, and each test must report
one passed, zero failed. Build errors, wrong names, missing tests, and zero-test
results stop the study. Frozen server/driver/startup hashes are verified after
the gates. Arguments private and shared public correctness gates are tracked
separately by their own execution; this workflow does not invent those results.

## Workloads and observations

| Study | Memory, Embedded + TCP | Write + Sync, Embedded + TCP |
|---|---|---|
| metadata | fcall_calls, fcall_acl, fcall_loop, get | fcall_calls, get |
| arguments | fcall_calls, fcall_bytes_small, fcall_bytes_large, eval_loop, get | fcall_calls, fcall_bytes_small, get |

Both A/A and A/B use six paired blocks per case, at least 1.5 seconds and at
least 1,000 complete commands per cell, with 32 verified warmup commands. The
canonical case order alternates role order independently for every case: three
parent-first and three peer-first pairs. Case order is shuffled using the fixed
seed. Each complete A/A panel precedes A/B; no pair is discarded or retried.

The existing workloads retain their command bodies and validation semantics.
New workloads are:

- `fcall_acl`: one complete FCALL executes 16 GET permission checks and 16
  CONFIG GET permission checks through `redis.acl_check_cmd`. Every returned
  integer must equal 32. This measures actual valid command identities and
  family-subcommand resolution without executing CONFIG itself.
- `fcall_bytes_small` / `fcall_bytes_large`: one complete FCALL receives a
  binary ARGV value of 256 / 65,536 bytes. The fixed byte pattern covers all
  256 byte values, including NUL and invalid UTF-8. The function executes native
  SET and GET, verifies the read bytes against its argument, and returns
  `[length, payload]`. The driver compares both the length and every payload
  byte on the cold call, every warmup call, and every measured call. Final GET
  is verified separately. Embedded paths additionally inspect the actual
  backing store through native `read`; Write/Sync close and reopen the native
  store and check both the command result and native bytes again.

The fixed payload starts with `0x13`, so its physical native string bytes equal
its logical bytes. Native strings beginning with `0xff` require escaping; this
particular performance workload does not exercise that prefix case and makes
no claim that raw native storage always equals every logical string.

Binary input generation, terminal digesting, native final inspection, and reopen
checks occur outside the measured loop. Per-command validation remains inside
throughput/CPU measurement but outside individual command latency, as in the
inherited driver. A sample is one acknowledged FCALL, including SET + GET and
the returned binary payload. It is not one internal command or a local copy.
The large payload is excluded from durable timing to bound WAL production.
The binary workloads repeatedly supply the same payload, so their SET + GET
execution does not establish that every sample appends a new WAL record or
performs fsync. `fcall_calls` retains actual changing integer writes. No binary
result is described as a benchmark of changing-value Sync writes.

Cold command timing follows function-library preparation; it is not process
startup or a cold-cache claim. Embedded construction, TCP spawn-to-ready, cold
command, warmup, and steady-state measurements remain separate. TCP retains the
original externally owned server contract: final GET is checked, but the driver
does not claim a native reopen or direct cross-process memory inspection.

## A/A attribution gate and retained counterexamples

For each exact path/mode/workload, use the median of its six paired A/A ratios.
The declared acceptable ranges are 0.95–1.05 for throughput and process CPU per
command, and 0.85–1.15 for P99. The analyzer records every pair, each metric's
decision, and the matching A/A gate for each A/B case. Missing/invalid A/A is a
failed attribution gate. A failed gate makes that A/B case diagnostic; all A/B
observations still run and remain visible. A/A is never subtracted, and no
automatic retry or favorable subset selection occurs. Evidence integrity and
performance attribution are reported separately.

Passing these median thresholds is not a proof of exclusive physical cores,
statistical significance, steady-state tail stability, or Pareto improvement.
For every individual cell, the driver and analyzer report whether its actual
command count reaches 10,000. Below this reporting floor, P99 is explicitly an
observation, not a stable-tail claim. This floor never relaxes the P99 A/A
threshold or removes a cell; even meeting it alone does not prove stable tails.
Individual anomalous pairs remain explicit limitations.

## Topology and resource ownership

The inherited `RUNNER_TEMP/pr158-lua-heavy.lock` is held across both builds,
startup observations, A/A, A/B, and analysis; its descriptor/inode are passed to
the serial runner. Allowed logical CPU IDs, CPU topology, host counters, cgroup
and pressure observations remain recorded. Disjoint logical masks alone do not
prove physical-core isolation. Independent study runners never share this
timing host.

Embedded uses four explicitly constructed shards. TCP starts with positional
`32`, which is the **connection limit**, not a shard count. TCP's native shard
count comes from the server default and is not directly observed here. New
manifest/startup records therefore state connection limit 32 and unknown shard
count. The old archived records are not edited. Within each path, parent and
candidate still receive exactly the same startup arguments and CPU masks;
cross-path differences do not isolate transport alone.

All raw measurements, exact histograms, source/feature identities, setup/cold
observations, and failure logs are retained. The artifact omits the six frozen
ELFs to limit storage, while retaining their hashes and the original inventory;
driver-managed temporary stores remain governed by the inherited lifecycle.
