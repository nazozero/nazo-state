# Session F original replication evidence audit

The original run remains failed: 14 completed AA cells, one partial AA cell, and zero AB cells. No AA quality gate or candidate performance acceptance was reached.

## Actual completed observations

All rows used the same parent ELF. Local P16 latency and whole-window replication completion latency are distinct measurements.

| Cell | Windows | P16 samples | Seconds | Local P99 us | Whole-window P99 us | WAIT P99 us |
|---|---:|---:|---:|---:|---:|---:|
| AA-00-memory-replicated-get-A | 2844 | 91008 | 5.001 | 79.679 | 1925.119 | 59.583 |
| AA-00-memory-replicated-get-B | 2846 | 91072 | 5.001 | 79.999 | 1911.807 | 57.695 |
| AA-00-memory-replicated-mixed50-A | 1000 | 32000 | 23.043 | 132.223 | 24281.087 | 21463.039 |
| AA-00-memory-replicated-mixed50-B | 1000 | 32000 | 23.117 | 130.047 | 24297.471 | 21561.343 |
| AA-00-memory-replicated-set-A | 1000 | 32000 | 26.042 | 147.199 | 27033.599 | 23642.111 |
| AA-00-memory-replicated-set-B | 1000 | 32000 | 26.044 | 151.167 | 27033.599 | 23609.343 |
| AA-00-memory-standalone-get-A | 3591 | 114912 | 5.000 | 67.327 | 1532.927 | None |
| AA-00-memory-standalone-get-B | 3653 | 116896 | 5.000 | 67.135 | 1497.087 | None |
| AA-00-memory-standalone-mixed50-A | 3446 | 110272 | 5.001 | 70.783 | 1881.087 | None |
| AA-00-memory-standalone-mixed50-B | 3192 | 102144 | 5.001 | 76.863 | 2269.183 | None |
| AA-00-memory-standalone-set-A | 3330 | 106560 | 5.000 | 71.487 | 1639.423 | None |
| AA-00-memory-standalone-set-B | 3343 | 106976 | 5.001 | 71.487 | 1628.159 | None |
| AA-00-sync-standalone-set-A | 1000 | 32000 | 122.713 | 6983.679 | 141557.759 | None |
| AA-00-sync-standalone-set-B | 1000 | 32000 | 122.383 | 6696.959 | 136445.951 | None |

The failed replicated Sync cell completed 696 windows / 356352 data commands / 22272 P16 batches before the 180-second rejection. Its partial prefix observations meet the request and offset bounds, but its final CPU, final-state, histogram and independent Sync-reopen checks did not complete. They are not inferred from the partial CSV.

## Source and actual executable identity

The audit hashes every recorded production source against immutable native Git blobs, replays the frozen Cargo/artifact/rustc checks, and verifies all four actual executable hashes. Both original manifests passed; the recorded source path was identical and target directories were independent.

- parent: `b266f875110e982443b9a03512973e52739253b2`; 530 native source files matched; actual server ELF `a3e005337656a2c4ba392f299b656230b54251f9cb5ab1b7a91c81dece9ce67f` (75779584 bytes).
- candidate: `03faf3de748948bbdf0a33b5de83edbedd969618`; 531 native source files matched; actual server ELF `7ad46ac93b3887e855fb52f7c99d2cfa2ab17a2d0e941c7358b851abf6d9c39d` (75777792 bytes).

The complete JSON retains actual full default features, source trees/manifests, fresh:false targets, rustc codegen, CPU deltas and per-process RSS/PSS, with separate local/window/WAIT metrics. The optimized profile is O3, LTO off, debug info zero, CGU128, Rust 1.100.0. This is not the default ThinLTO profile.

## Independent new budget assessment

Proposed new registration: 600 seconds per cell, 18000 seconds total, 330-minute measurement step, 360-minute job. Keep all eight cases, 1000 windows / 32000 P16 minimum samples, six AA plus six AB pairs, semantics and quality thresholds unchanged. Start all 192 cells from zero; the 14 observations above are capacity evidence only.

Observed fixed construction/setup: 683.915 seconds. Observed 14-cell wall time: 400.451 seconds. Linear extrapolation of the failed Sync cell gives 258.621 seconds per 1000 windows. This is not a measured completed cell.

Including a conservative explicit reopen allowance, estimated complete execution is 11747.650 seconds (3.263 hours). The new per-cell and total budgets provide approximately 2.320x and 1.532x this estimate, respectively.

| Capacity multiplier, including fixed work | Projected seconds | Within 18000 seconds |
|---|---:|---|
| 1.0x | 11747.650 | yes |
| 1.25x | 14684.563 | yes |
| 1.5x | 17621.475 | yes |
| 1.75x | 20558.388 | no |

The 330-minute step leaves 1800 seconds beyond the controller deadline; the 360-minute job leaves a further 1800 seconds for setup and evidence upload. The separate native evidence job remains 30 minutes. These are operational margins, not permission to accept late results. At 600 seconds for all 192 cells, execution would require 115200 seconds; the total deadline still intentionally rejects that case.

Required synchronized changes: plan max_cell_seconds/total_seconds; driver MAX_SECONDS and its derived output/loop/reportable logic; positive control fixture max_seconds; controller's two literal deadline messages; measurement step/job timeouts; explicit new execution registration and current-budget documentation. checks.py already validates against the plan. Do not change Git/manifest command timeouts, WAIT 5000ms, global-prefix polling 5s, histogram minima, phases, bounds, dispersion gates, or persistence/reopen behavior.

## Preserved failures and provenance

[Original run 48818523513](https://github.com/nazozero/nazo-state/actions/runs/48818523513); [artifact 16542867501](https://github.com/nazozero/nazo-state/actions/runs/48818523513/artifacts/16542867501); original ZIP SHA-256: `fa5adebd93dbdf07b963b7b9d30a282f17461437ef66cc9ea48aad966c9c433a`. [Native evidence commit](https://github.com/nazozero/nazo-state/commit/ebe64615f4a9e7548b76aa99475d03833c4f2ad2) is `ebe64615f4a9e7548b76aa99475d03833c4f2ad2` (504 non-ELF files; the original Actions artifact retains all four ELFs). The initial parser failure remains at `e1dd318381bdb57a1242662475e06a0bbda60183`. This audit uses the original frozen tree `c6277a48d3cca8a42bbeaefb8cf8ff1151ae11e2`, with remote `822e2cef8394bd3f3a8b9d2026a50944e1bc9f60` and its identical local remap `950dfffeaef71343b62593a961610b8f837fda62`.

No product compilation, database process, new measurement, retry, or threshold change was executed by this audit.

## Reproduce this read-only audit

Supply a native Git checkout containing the frozen remote harness and product commits, or the recorded same-tree local remap, plus the original directly downloaded artifact. The script never fetches, builds or starts services.

```sh
python3 -B audit.py --repository /path/to/native-checkout --raw /path/to/unpacked-artifact --archive /path/to/original-artifact.zip --output /path/to/new-audit-output
```
