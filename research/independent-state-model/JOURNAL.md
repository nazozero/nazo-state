# Research journal

## Checkpoint 0 — isolated foundation (2026-11-29, Asia/Shanghai)

- Created issue #4 and branch `research/independent-state-model-20261129` from
  baseline `306d40af3cbf2fa591ddc7735064078ce2000903`.
- Read baseline API and semantic/design contract; no parallel research candidate
  was read. A preliminary workspace filename inventory exposed other checkout
  names; their research contents were not opened. All subsequent repository
  access is restricted to this isolated checkout and fixed baseline.
- Available compiler is rustc 1.100.0 (`0ef1bc386`, 2026-11-09), LLVM 23.1.5.
- Visible host: x86_64 Linux 6.18.57, Intel Xeon Platinum 8573C, 9 allowed logical
  CPUs (0..8), approximately 9.7 GiB visible RAM. This is a virtualized/container
  environment; physical topology and cgroup quota files are not exposed.
- Started separate supporting audits of baseline semantics and published lower
  bounds/prior art. Neither may inspect other parallel tracks.
- No experiments run and no candidate chosen at this checkpoint.

Next: run fixed-toolchain baseline tests, finish cost/prior-art inventory, derive
and try to falsify candidate hypotheses before implementation.
