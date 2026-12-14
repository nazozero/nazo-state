# Session A — embedded integration, 2026-12-14

## Recoverable state at 02:14 UTC

- Product head: `5e28b7b9680d5e3575ee08f8d9ac342bcaf06f7b`, ordinary fast-forward on the existing `feat/redis-capability-modules` PR #158. Main remains `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`. No merge, force push, new PR or main/H-branch change.
- H48/H51/H52/H53 are integrated in `e8708cc5b0f88b129fca03f1e0c6f8d15989710c`; H54 and stronger physical peak control in `62f751a0c3bbca8807f9d4c4b2b2712fbf61aff2`; late H55/H56 and mixed-cycle control in the current head. Only core/test deltas were taken; the existing A service changes were preserved. Product source manifest has 2846 entries and passes.
- H55/H56 independent library verification: 282 passed, 2 pre-existing ignored. Six concurrency controls repeated 12 times, 72/72 passed with one executed test verified per invocation. The additional physical control uses 16 writers, 64B/4KiB alternating GETDEL/validate/drop/SET, both with and without concurrent usage queries, then reconciles exact allocation, payload, key count and peak with the physical tables.
- Current-head CI: Engine `49195810775`, Redis `49195810797`, pending at checkpoint creation. The prior H54 exact-head Engine `49189030937` passed all 19 jobs and Redis `49189030935` passed; see `ci-receipt.json`. Never substitute those prior-head gates for the current head.
- H54 frozen acceptance completed and is preserved below. The current head is now building on the independent CNB hap environment (8 CPUs/16GiB, worker CPUs 183–186; controller CPU 190). Controller PID 97964, `/root/a158-hap/h56/run.py`, status `/root/a158-hap/h56/status.json`, started 02:08:07 UTC. Browser code-server tab 1267789128, existing `aNewEnv` handle. It first links an H54 cycle driver before replacing the shared feature artifact path, then builds/links the current full product, and only after all compilers finish runs 15 smoke + 912 original + 144 cycle windows. Preserve errors instead of restarting blindly.
- New final cycle matrix: equal 64B, alternating 64B/4KiB, initially mixed 64B/4KiB, each with one/four callers, 1024 independent keys per caller, 8192 warm-up pairs and 1048576 measured pairs per caller. Comparisons are main/H54/new head and exact H54 A/A. Throughput counts whole GETDEL/validate/drop/SET pairs; P99 samples an entire pair. The original 44-cell matrix compares main/original PR/current head and original-PR A/A.
- H was told in [A 7685178198](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7685178198) that H55/H56 were received and A is completing the final integration; further exploratory work belongs to the next round. No researcher was added, rus/hpi were not used, and no local Docker was started. TCP is subsequent work.

## Completed H54 full default release evidence

- Main `6b95449d`, original PR `6b432b00`, H54 integration `62f751a0` all built on the same hap checkout/toolchain with `cargo build --release --locked -j1 -p nazo-state-server --bin nazo-state-server --message-format=json`. Rust 1.100.0, unchanged O3/ThinLTO/cgu=1/debug=1. No inherited RUSTFLAGS/profile overrides. Serial Cargo and disabled build pipelining affect scheduling only.
- Default original/current products include core fixed-clock/json/key-watch/persistence/probabilistic/replication/search/timeseries/vector and all default service capability features. Main retains its actual smaller default feature set. This is the requested default-product comparison, not an artificially feature-equalized core build.
- `h54-default-release-evidence.tar.gz`: 237647 bytes, SHA256 `2428e1c222fd159737b3f9d20b0f2d42cc9e1210ed4594996eac625da26bb442`. Contains exact drivers/controller, plans, compiler/build/link receipts, all raw data, errors, process isolation evidence and results. Raw 912-window SHA256 `4ea2bc5bc35b322ba7c7f4cf6dd157faa36d9f098811a3ef85c809609128f5cf`. Local analyzer recomputation exactly reproduces the remote CSV/JSON/Markdown files.
- 44 cells × six randomized/reversed rounds, 912 windows, all returned-value/end-state checks passed. The 0.2-second observer recorded no foreign named compiler or benchmark in the visible process namespace. All owned builds and linkers completed before timing. This does not claim exclusive physical-host ownership.
- `h54-RESULTS.md`, `h54-paired.csv`, `h54-absolute.csv` retain every cell, including A/A and adverse observations. Ratios are medians of within-round ratios; no A/A subtraction or speed-based sample removal.

| H54 versus original PR, 4 callers | Throughput | CPU/call | P99 |
|---|---:|---:|---:|
| New-key insertion, 64B | +44.80% | -31.76% | -2.39% |
| Prefilled GETDEL, 64B | +33.89% | -22.04% | -16.36% |
| SET, 64B | +10.15% | -3.30% | 0.00% |
| Variable SET, 4KiB/4KiB+1 | +2.57% | -3.48% | 0.00% |

### Adverse evidence retained

- Against main, small variable SET remains -4.71% single and -7.49% four-caller throughput; CPU +4.93%/+6.45%. Four-caller P99 +7.14%, P99.9 +13.96%.
- Against main, MGET (four keys per call) remains -6.44% single and -4.43% four-caller throughput, CPU +6.91%/+5.89%. Single-caller MGET is also -3.05% versus original PR (six adverse throughput pairs); this is not dismissed as noise.
- Native four-caller GET throughput versus main: 64B +0.43%, 4KiB -0.83%, 16KiB +0.81%. 4KiB P99 +1.72%. These results do not establish global dominance.
- Commands GET/four callers versus original PR: throughput -2.08%, CPU +1.29%, 16-command-batch P99 +3.14%, six adverse throughput pairs. Short-lived PING/single: connections/s -3.09%, CPU/connection +3.18%; retained/four: -2.97% throughput. Preserve the complete batch latency units.
- Single insertion versus main is -7.66% median paired throughput, but original-PR A/A is itself -5.86%; all observations remain. Prefilled GETDEL/four has one H54 window with 24.82ms aggregate runqueue wait; main has one with 29.68ms. Those samples were not removed. A/A and runqueue context limit causal attribution; they do not cancel regressions.
- Small Native process PSS is roughly 1.1MiB higher than main. For single 64B GET: medians main 2927KiB, H54 4066.5KiB. Most of the difference is file-backed mapped code; anonymous memory also rises. Four-caller prefilled GETDEL PSS paired delta +3965KiB versus main and +2104KiB versus original PR includes larger allocator/measurement state. These are process measurements, not engine-owned-allocation figures and not peak RSS.
- H55/H56's full-cycle counterexamples were handed off after the frozen H54 matrix. Therefore H54's one-direction gains do not imply alternating-cycle performance; current-head acceptance remains pending above.

## Review and boundaries

- Allocation lanes are bounded; full usage queries close active phases. H55 permits only consumption of actual nonnegative local released bytes. H56 uses the existing phase lock to redistribute other released balances and only previously observed peak headroom; shortages that would raise the peak close normally. Partial redistribution remains conserved if the final lane CAS loses. Scalar transition additions are preserved by RMW folding before the publishing guard exits.
- Mixed owner take validates under the same exclusive guard, locates the real heap/compact owner, and charges that owner's footprint. Deadline metadata, access/watch state and catalog/indexed/persistent paths retain the tracked fallback. No WAL, atomicity, acknowledgement, return-value or reliability contract was weakened.
- H53 added eight 64-byte lanes and a mutex, about 520B per instance versus H52 (not a claim about total PR memory delta). H55/H56 add no further allocation fields; query/phase-lock contention and complexity are real costs. The final report must not claim Pareto dominance on every metric.
- Two unchanged original-PR full-release builds on the 9.7GiB local cloud executor were SIGKILLed, including a serial attempt. No windows were measured there. The larger independent hap environment resolved the build-resource blocker without changing the release profile. Initial canceled debug test builds and successful retries are preserved in `local-correctness-evidence.tar.gz`.
- The former A's 816-window panels remain disqualified by recorded foreign compilation/benchmark interference. They are not reused as isolated acceptance. Existing checkpoint `80e46718` retains them.
- Final work: finish the exact current-head CI/default-release panels, retrieve and verify archive/index hashes, retain the complete results and counterexamples here, and post a concise final #158 comment. Do not merge, update main, start TCP experiments, create a new PR/researcher, or commandeer H's machines.
