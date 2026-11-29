# Recovery

## R0 — restored, implementation and admission in progress

Branch: `research/33-minimum-coordination-round7`, parent
`2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`.

Read README and the independent reviews. Do not repeat prior rounds' completed
campaigns. All new work is confined to `research/minimum-coordination/`.
Production/main and other researchers' branches are unchanged.

Current work: safe transaction guard-array control; rejected-candidate Drop
outside the lock; same-table Mutex, explicit fair transaction release and parked
writer Inline controls. Fixed-count native workloads will replace the former
variable completed read/write mix as the principal performance comparison.
No round-seven performance result is claimed at this checkpoint.

Exact available toolchain (environment-specific):
`/workspace/scratch/2e9d55551e95/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin`.
Cargo dependency cache:
`/workspace/scratch/d692b3b2d8c8/toolchain/cargo`.

Before timing: finish source review and lifecycle tests, freeze the complete
source and binary hashes, publish the source checkpoint, and record the exact
finite condition matrix. Preserve every run, failure and regression. Then audit
the raw data and write the F handoff with concrete patch and semantic boundaries.

The user explicitly prioritizes deleting work/structures, complete execution
paths, fair controls, and jointly better throughput/CPU/memory/tails. Do not
promote a spin protocol or a fairness policy from one isolated hotspot result.
