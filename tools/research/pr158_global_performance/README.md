# PR #158: default release performance runner

The first five panels are frozen in `frozen-runs.json` before any product build or performance measurement. Their candidate is `7b434a55b2d6718453ed5857234efed7c9eda8cb`. Native/TCP compares directly with main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; Commands/request uses the original API baseline `3207c15d75d926846fde6d3e368d4de81a4dca3d`.

| Panel | Cells | Scheduled windows when every A/A gate qualifies |
| --- | ---: | ---: |
| Native/TCP Memory, including TCP4 and shared-key reads | 22 | 352 |
| Native/TCP Write, including TCP4 | 19 | 304 |
| Native/TCP Sync, including TCP4 | 19 | 304 |
| Native/TCP large values | 4 | 64 |
| Commands/request across Memory, Write and Sync | 6 | 96 |

Each panel runs on its own runner. Four balanced pairs of every A/A cell finish before any A/B cell. A cell rejected by its frozen A/A gate receives zero A/B observations; the failed observations and the skipped schedule slots remain in the output. Low sample P99 is described separately. No A/A subtraction, resampling, threshold changes, or automatic adoption occurs.

`framework.py` executes a single selected panel. Both arms use one exact absolute source/target path, a private Cargo home and a clean rebuild of every local first-party package. The checked-in release profile stays `opt-level=3`, ThinLTO, CGU1, debug1. Actual Cargo artifacts, rustc commands, feature graphs, source trees and compiler identity are checked. Native drivers use the core rlib from the same full service build. Native/Commands link that build's actual libc rlib; the wire client is built once against baseline libc and shared by all TCP windows. Product/driver ELFs and their direct rlibs are copied, hashed and retained before timing. Only this study's target directory is then released.

Memory/Sync windows request 5 seconds and Write requests 1 second, with a 1,000 batch execution floor and a 10,000 batch tail diagnostic. Sync may run for up to 120 seconds to reach its execution floor; Memory/Write use 20 seconds. A blocking batch can exceed the requested maximum and is recorded. Persistent windows monitor actual owned logical/allocated bytes every 10ms, with a common 4GiB budget and a 512MiB free-space reserve. SIGUSR1 stops a driver after a complete batch; a budget stop makes that observation ineligible. The old encoding estimate remains descriptive and does not cap a faster candidate's operation count.

CPU/RSS/PSS retain separate server, client and summed process views. Instrumentation-controller CPU is reported separately. Histograms, all adverse pairs, original stderr/stdout, guest steal/pressure, resource caps and every failed attempt remain available. Per-window ACKs are verified before a true SIGKILL and reopen; the independent 48-case Sync oracle additionally requires `crash_signal=9` for every case. These are process-crash observations, not physical power-loss evidence.

## Launch

The installed workflow is `.github/workflows/pr158-global-default.yml`. A push to `research/pr158-session-a-global-default-*` reads the committed five-row matrix and starts five isolated jobs. Dispatch also supports one exact comparison, including an explicitly pinned ancestor for independent candidates. Jobs do not cancel each other on failure and previous runs are not cancelled by a newer push.

For one runner with already accessible Git objects:

```sh
python3 -B tools/research/pr158_global_performance/framework.py \
  --candidate 7b434a55b2d6718453ed5857234efed7c9eda8cb \
  --comparison main-native-tcp --segment memory \
  --output /tmp/pr158-global-output --work /tmp/pr158-global-work \
  --budget-seconds 14400
```

Output/work paths must be new and outside the infrastructure checkout. Add `--plan-only` to resolve source contracts without compiling or executing the product; its output then names one new JSON file. Independent pairs use `--comparison paired-native-tcp` or `paired-commands-request` plus `--paired-baseline FULL_SHA`.

The frozen execution budget is four hours per job, inside a 330-minute workflow limit. Actual runner memory/cgroup limits, disk space and compiler GNU-time receipts are retained. This is a budget, not a claim that the runner has sufficient memory: a real default-CGU1 OOM or timeout is preserved and requires a reviewed change of capacity. No profile fallback is permitted.

## Local controller verification

```sh
python3 -B -m unittest discover -s tools/research/pr158_global_performance -p 'test_*.py' -v
```

The recorded 18 passing tests cover only Python control flow, synthetic source/profile and A/A rejection controls, real Python-process termination/counters, and Git source contracts. They are not product correctness or performance results. The original restored-source references remain in `recovered-source-provenance.json`.
