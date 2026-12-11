# Session D: focused hook repeat

Declared on 2026-12-11 at 10:45 UTC, after the first four-arm study and before
this repeat executes. This resolves a concrete remaining risk; it does not
replace, pool with, or adjust the first observations.

The first hook study (run 48762788447, job 149906724558) measured strong loop
improvements but adverse TCP native-call and GET results. Its same-ELF GET
calibration was also unstable. The raw first-run data and all adverse values
remain part of the result. The first runner alternated order globally after
shuffling cases; it did not guarantee equal AB/BA counts for each individual
case. This repeat guarantees three AB and three BA pairs per case.

## Frozen comparison

- Parent: `3207c15d75d926846fde6d3e368d4de81a4dca3d`.
- Candidate: `f4bedd2cedeb4b932cc24325eb7142fa1a4f3d0d` (unchanged production).
- Same dedicated Actions runner for both arms; fresh builds at the same
  absolute source and target paths; Rust 1.100.0; O3, LTO off, debug 0, CGU128.
- All server capabilities stay enabled. Actual Cargo artifacts and rustc
  invocations must establish feature/profile/dependency equality.
- The Rust driver, remote builder and independent analyzer are unchanged
  from study commit `f920e0bc13af759cbc32c66d809e9a6377657341`.
- Memory only, embedded and TCP, with `fcall_loop`, `fcall_calls`, `eval_loop`,
  and `get`. These include both instruction execution and the unresolved
  native-call/ordinary-command controls. No persistence claim is made here.
- Separate A/A then A/B panels; six pairs per case; each observation at least
  1.5 seconds and at least 1,000 verified measured commands; 32 warmup commands.
  No workload, duration or case selection changes after outcomes are read.
- Cases are shuffled using the existing fixed seed. Arm order alternates by
  block and canonical case index, independently of the shuffled ordinal.

## Diagnostics and interpretation

The Python runner additionally records CPU/IO pressure, cgroup mount-root
`cpu.stat`, `cpu.max`, `cpuset.cpus.effective`, and its `/proc/self/cgroup`.
These reads occur before and after each cell, outside all driver timers.
Absent files are recorded explicitly. Mount-root counters are not assumed
to be the job's exclusive cgroup and do not establish exclusive host ownership.
They are diagnostic evidence, never terms subtracted from performance values.

Report all six ratios, paired median/geometric mean/range, original histogram,
server and client CPU separately, cold/setup measurements and memory. For the
repeat, same-ELF paired medians beyond 5% for throughput/CPU or 15% for P99
mark that case/metric as unstable for attribution; individual-pair excursions
remain visible even when the median stays within those bounds. Those bounds
are diagnostic gates, not a rule to delete a case or correct an A/B ratio.
An unstable control or repeat inconsistency prevents a universal improvement
claim. Strong improvements and unresolved or adverse cases are reported
separately; no arithmetic or statistical pooling with the first cohort.

This is a short focused repeat, not a long stability run or a proof of global
Pareto optimality. The common semantic checks and exact-source runtime tests
retain their original coverage boundaries.
