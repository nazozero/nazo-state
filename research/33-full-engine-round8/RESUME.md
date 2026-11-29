# Recovery — R1 source admission

Parent complete engine: `ac8f72426d1563c524b933df5c50b9980f461033`.
Inherited P7: `8250e7456092ccb880f4ef38478255d44b47d9f5`.
Branch: `research/33-full-engine-round8`.

The complete transaction retirement candidate, native lifetime tests, full public
engine harness, exact finite PLAN and independent allocation census are present.
Production code changes only retirement storage (17 added / 10 removed lines),
plus a targeted private error test. Normal timing has no census or phase hooks.
No eighth-round throughput, CPU or tail conclusion exists at this checkpoint.

The independent allocation census has 144 consistent counts and 342 exact native
destructions. Replacement-only pairs delete two retirement allocations; actual
deletion retains one. This is not a performance adoption decision.

PLAN.json fixes 21 cases, 282 processes, three repeats and separate throughput /
latency passes: 1,336,800,000 completed operations if all processes succeed.
The runner retains every run and checks source / ELF before and after timing.
Source reviews and the actual release ELF admission must pass before execution.
Independent phases diagnostics preserve the 64 slowest joint observations per
role; marginal phase percentiles must never be added as a tail attribution.

Do not repeat the seventh-round 390-process P campaign, F's 450/108 observations,
or Q's completed 403/31 processes. Read their fixed checkpoints instead.
Do not adopt the rejected guard array, fair unlock, general lock replacement or
full-hash prefilter. Preserve the existing rejected-value Drop fix.

Environment-specific toolchain:
`/workspace/scratch/2e9d55551e95/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin`.
Cargo cache: `/workspace/scratch/d692b3b2d8c8/toolchain/cargo`.
Current guest allows affinity CPUs 0–8. Physical exclusivity/topology and PMU
remain unverified; fresh diagnostics will record actual availability.

No main merge is authorized. GitHub issue #33 and F's #42 are the authorized
research checkpoint and delivery channels. This repository-backed work is
preserved in the independent research branch, not duplicated elsewhere.
