# CounterBank stock-default screen — prepared, not executed

The independent publication tree contains only this workflow and these research
files. Normal repository CI and its service CGU override are absent. Preparation
performed no product build, workload window or publication.

## Frozen identity and reuse

- Baseline `c776ac89d4a645539c3fa47358a83733aeb9d73c`, tree
  `a3f328bb3c94eb1d1337841874361bf4d675f60d`.
- Candidate `b01b52aa5ef03fb6733ed599e7e84870e374d700`, tree
  `c162c3bc0a3a2c4184ca4190d75b0b08058ce7ec`.
- The allowed difference is diagnostics code, common Counter tests, checkpoint
  and source manifest. No C, typed Lua or lifecycle leaf is added.
- Two detached native Git sources and independent target directories; serial
  `cargo +1.100.0 build --locked --release -p nazo-state-server -vv`.
  No feature option, profile override, CPU specialization or target-cache reuse.
  Fetch is native `--depth=1`; source/tree/profile/feature checks and the two-tree
  difference do not require ancestry or historical archives.
- Source/default-feature closure and three actual rustc commands (core library,
  service library, service binary) must establish O3/CGU1/debug1/final ThinLTO
  and all nine default capabilities. A missing audit stops before measurement.
- Each independently built ELF gets a SHA256 identity. `base_alias` is a hard
  link to the identical baseline ELF, not a second compiler result.

`client.rs` is byte-identical to
`18ac31ce42226e04e32a0f32d15d85aecbcce5af:research/pr158-session-h/client.rs`;
SHA256 `6f01fb8a4487d7bf7ec5d0314c51066c5e1e7ce2e60f8057f7a3cf10beb80f4f`.
It retains preseed, four warm cycles, exact RESP and final-key validation.
`run.py` retains H's window protocol with explicit CPUs/raw counters/outer deadline.
The scheduling loop is H's `7c4f71a6d0f14c1ded137389ba5a8a0539135af2` panel2 loop:
per-cell arm order is reversed in each paired lane; cell order is reshuffled.
The small source/feature/actual-rustc audits come from
`9430f6adf9af4b3cfe7ae7e3521a473aa460a1f6`; its large study is not imported.

## Panel and bounds

Indexes `0,1,2,3,4,6,7`, scale **4**, three arms, six mirrored rounds: **126
windows**, seed `202612120655`. The full order is written before compilation.
All cells use 16 real client connections.

| Index | Operation | Pipeline | Value bytes | Commands/window | Batch samples/window |
|---|---|---:|---:|---:|---:|
| 0 | GET hit | 16 | 64 | 19,660,800 | 1,228,800 |
| 1 | SET changed values | 16 | 64 | 13,107,200 | 819,200 |
| 2 | MGET four keys | 16 | 64 | 7,372,800 | 460,800 |
| 3 | 80% GET / 20% SET | 16 | 64 | 16,384,000 | 1,024,000 |
| 4 | GET hit | 64 | 4096 | 1,638,400 | 25,600 |
| 6 | PING | 16 | 64 | 19,660,800 | 1,228,800 |
| 7 | GET miss | 16 | 64 | 19,660,800 | 1,228,800 |

Require >=4 allowed logical CPUs and complete consistent sysfs package/core/SMT
information. Sort whole reported core groups and choose the nearest balanced
prefix/suffix partition, each side >=2 logical CPUs; earlier cut wins ties.
No reported core or sibling crosses roles. Record real masks and reported core
counts; do not claim host physical-core identity or exclusivity. The controller
shares the client mask; its CPU time is retained in command receipts.

Preflight requires **>=9GiB effective available memory**, the minimum of observed
MemAvailable and any visible finite cgroup remaining budget. The previous same-host
stock -j1 child peak was 7.282GiB and ended SIGKILL; this threshold leaves >1.5GiB
above that reference, but RSS includes mapped memory and this is neither a
successful-build peak nor an incremental anonymous-memory bound. Existing local
receipt: `/workspace/scratch/4d4e8a4886fb/baseline-build-resource.json`, source
`e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`, exit 101; its companion build log
identifies service-rustc SIGKILL. No public receipt URL has been verified. This
does not prove another build fits. Reserve **24GiB disk**
across the assigned filesystems: 20GiB for two targets, 1GiB sources, 2GiB registry,
1GiB retained ELFs. This is a prior budget, not a measured target peak. Insufficient
CPU/memory/disk is `blocked`, with zero builds/windows. During commands, a 250ms
observer stops on effective available memory <1.5GiB or target free space <512MiB.

Each window has a **60-second process-group deadline** including startup,
preseed, warmup, measurement, final check and cleanup. A timeout or surviving child
is marked invalid, then its group/owned descendants are killed and actually
reaped via child-subreaper/waitpid ownership. Incomplete cleanup stays invalid.
An observed exit after the deadline is invalid even when the child returns zero.
The first invalid stops the study; no retry, replacement or row removal.

Builds each have **20 minutes**. The **controller has 70 minutes total** and the
**job has 90 minutes** for setup/install/retaining evidence. A new window requires
its full 60-second allowance plus cleanup reserve; otherwise status is `incomplete`.
The caps do not promise completion: two maximum builds plus 126 maximum windows
would take 166 minutes. No smaller panel, reduced profile or replacement run is
started on exhaustion. The full panel is 1,754,726,400 commands; its longest window
requires at least 327,680 commands/s even with zero setup/check time. The 4KiB
window has 6.25GiB value payload. CPU count alone does not prove feasibility.

## Interpretation and remaining work

Retain every completed row plus the first failure's phase, bounded tails and
cleanup evidence, including successful-command outputs when subsequent profile,
JSON or identity validation fails. Summary requires all 126 valid windows and six AA/AB pairs per
cell. Report all six values/deltas, median, maximum absolute delta and favorable
count; retain negative values and do not subtract AA. P99 is a **complete pipeline
batch**, not per-command latency. PSS is a server snapshot, not peak memory.
Raw process CPU nanoseconds/work counts, client core-equivalent/headroom, steal,
and raw cgroup before/after snapshots remain in every window row. These snapshots
cover the whole window, including startup/check/cleanup, and ancestor groups may
include other work; visible `cpu.max`/`cpu.stat` are not used to manufacture a
quota-corrected utilization number. Logical-CPU headroom does
not prove spare physical capacity under SMT, quota or waiting. Client-bound results
are not service-capacity claims or a reason to excuse unfavorable results.

Before execution, adopt **H gate6**, not gate5:
`7c4f71a6d0f14c1ded137389ba5a8a0539135af2:research/pr158-session-h-cost/results/gate6.txt`.
Change is the median of six paired percentages; noise is the absolute AA median.
At least **3 of GET/SET/MGET/MIX** must have both throughput gain and server-CPU
decrease greater than their own noise to merit follow-up. Any of the seven cells
has a material harm if throughput/CPU/P99 loss is **>3%**, is adverse in **>=5/6**
pairs and exceeds its own AA noise: the result is **HOLD**, without extending this
candidate's rounds. No new PSS percentage veto is added; all PSS evidence remains,
and stable unfavorable PSS requires cold-allocation and anonymous/file follow-up.

Final stdout has seven compact cell summaries: absolute base/base_alias/candidate
medians, separately labelled paired-percentage medians and favorable counts for
every metric, followed by the gate status and reasons. Raw six-pair values remain
in the artifact. Display rounding is not used in gate decisions. A ratio of
absolute medians is never substituted for the median paired percentage.

Mechanical success means the frozen screen completed, **not candidate adoption**.
`FOLLOWUP_ELIGIBLE` only authorizes considering subsequent validation. Cold
allocator cost, longer runs, embedded paths, the remaining main gap and combined
leaves remain unvalidated. Only new compact JSON/JSONL evidence is retained;
no ELF, target/source archive or old artifact is uploaded.

General source/target/binary/cargo-home/output paths are configurable before a run;
source/target/binary roots are fresh and targets remain independent. A registry
cache may be reused, but inherited Cargo config and target/ELF reuse are rejected.
The local tmpfs route is **BLOCKED** by the reviewed capacity evidence, with zero
local builds/windows. There is no local topology fallback, locking or local
execution mechanism in this CI definition.
