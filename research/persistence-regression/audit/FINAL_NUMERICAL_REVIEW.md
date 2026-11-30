# Independent final numerical review

Reviewed measurement source: `835a35653b9030727714eb058f1da8a579257e26`.
Reviewed all four downloaded formal plans under
[`evidence/formal`](../evidence/formal). No measurement was rerun, extended or
selected for favorable direction during this review.

## Adoption decision

**The new prepared contiguous-frame candidate does not pass the adoption gate.
Keep the existing production baseline; preserve the candidate as a measured
research result, not a validated upgrade to F.**

The full-path results do not demonstrate a workload in which this added change
reliably improves throughput, CPU and tails over the inherited `prior` candidate
at no compensating cost. Some observations improve, including three of four
fixed-topology 4 KiB P99.9 observations. However, in that same panel throughput,
high-precision CPU, P95 and P99 are each adverse in three of four repeats. In the
default-hash main panel, single-worker throughput is adverse in all three
candidate/prior pairs, and mixed50 P99.9 is adverse in all three pairs.

This does not invalidate the candidate's correctness or structural changes. It
means those changes have not earned a performance adoption claim. Nor does it
promote `prior`, which still has adverse evidence of its own. No automatic
strategy, payload threshold or background writer is justified by these data.

## What was independently checked

The review read the gzip rows directly and recomputed the following separately
from the generated summary tables:

- Four manifest/index/COMPLETE chains have **90 + 40 + 10 + 12 = 152** rows.
  Every compressed row's SHA256 matches its index, gzip decompression/CRC
  succeeds, index order matches the manifest, and every process returns zero.
- Measured calls are **9,000,000 + 4,000,000 + 120,000 + 196,608 = 13,316,608**.
  These are calls, not a claim that every call writes exactly one key. Main and
  ablation have 100,000 calls per row; diagnostic and lifecycle are not admitted
  as 100,000-sample P99.9 acceptance observations.
- The main plan has six implementations × five scenarios × three repeats;
  ablation has five Nazo variants × two scenarios × four repeats; diagnosis has
  five variants × two scenarios × one repeat; lifecycle has three variants ×
  two scenarios × two repeats. There are no duplicate or missing conditions.
- All **304** pre-reopen/recovered whole-value and cardinality confirmations
  match the declared dataset size. Per-row completed counts and zero errors
  match the plan.
- All **50** ablation/diagnostic Nazo rows have the exact same 256-element
  key-to-shard vector, including after reopening. The default main/lifecycle
  maps remain independently randomized and are recorded, not asserted equal.
- All manifests identify the same clean measured commit. Their **33 compiled
  input hash entries** and full generated-variant receipts agree. Independent
  `git show` reads verified **25 production input records** (variant/file pairs,
  not 25 distinct Git blobs), plus the
  benchmark source, Cargo manifest and Cargo lockfile (three more fixed files).
  Each generated Rust hash in the variant receipt agrees with the corresponding
  compiled-input record.

Executable identity records are:

| Plan | Recorded ELF SHA256 |
|---|---|
| Main + lifecycle | `9286c11d11f6facae6d41a88f52b0efb30b96a04369490fd8d79816a0429911a` |
| Fixed-hash ablation | `c0d123eef5d9685c690bff5165429238fc58597066b40d71ac370ff42d9a1c8c` |
| Intrusive diagnostic | `def058e32aaa1332190a7994d1a46c1c1d99158abd2b8a93e1c5189ad05b9e39` |

The artifact does not contain these ELF bytes; this is receipt consistency, not
an independent post-download hash of executable bytes. Root's completed full
analyzer additionally reports **17,040 checks, 152/152 valid rows, zero errors**;
its six warnings retain decreases in external-server VmHWM observations. Those
warnings cannot be converted into reliable monotonic or simultaneous peaks.
See [`validation.json`](../evidence/analysis/validation.json).

## Direct candidate/prior calculations

Each number below is the median of the **within-repeat ratio**, not a ratio of
separately computed medians. CPU is the high-precision benchmark-process clock;
for these Nazo-only pairs it includes all engine threads. Parentheses show
adverse repeats / observed repeats. Higher rate is favorable; lower CPU/tails
are favorable. Every repeat is retained.

### Default production-hash main panel

| Workload / workers / bytes | Rate | CPU/call | P99 | P99.9 |
|---|---:|---:|---:|---:|
| write / 1 / 64 | 0.983427 (3/3) | 0.969557 (1/3) | 1.009540 (2/3) | 1.129102 (2/3) |
| write / 4 / 64 | 1.012138 (1/3) | 1.014576 (3/3) | 0.989875 (1/3) | 0.992729 (1/3) |
| write / 4 / 4096 | 1.146221 (1/3) | 1.004097 (2/3) | 0.866048 (1/3) | 0.806896 (1/3) |
| tx2 / 4 / 64 | 0.995778 (2/3) | 1.015122 (3/3) | 1.013393 (2/3) | 1.001778 (2/3) |
| mixed50 / 4 / 64 | 0.999093 (2/3) | 1.021770 (2/3) | 1.004647 (2/3) | 1.023353 (3/3) |

The default 4 KiB result has favorable median throughput and tails against
`prior`, but it is not a uniform benefit: the third throughput ratio is 0.959672,
and CPU is adverse in two repeats. Other full-path workloads also prevent a
global adoption conclusion. These observations must not be replaced by only the
favorable 4 KiB row.

### Fixed-hash 4 KiB panel: the decisive contrary control

| Rep | Candidate/prior rate | High-precision CPU/call | P95 | P99 | P99.9 |
|---:|---:|---:|---:|---:|---:|
| 0 | 1.171808 | 1.007427 | 0.865584 | 0.812556 | 0.870612 |
| 1 | 0.974985 | 0.978077 | 1.034073 | 1.033294 | 0.958459 |
| 2 | 0.983315 | 1.008693 | 1.021611 | 1.050388 | 1.014632 |
| 3 | 0.994044 | 1.005893 | 1.003203 | 1.007729 | 0.958506 |
| Median | **0.988679** | **1.006660** | **1.012407** | **1.020511** | **0.958482** |

A large favorable first throughput observation does not erase the other three.
The candidate has not shown that moving CRC and changing the frame allocation
layout removes an actual end-to-end bottleneck without a throughput or CPU cost.

Fixed-hash single-worker candidate/prior throughput and CPU medians are
1.000986 and 0.998520, with two adverse repeats each. P95 is adverse in three of
four repeats; P99.9 improves in three repeats but the fourth ratio is 1.224263.
This is also insufficient evidence for a minimal generally beneficial change.

## Can the earlier regressions now be uniquely explained?

**No.** The earlier observations remain valid, but they are not reproducible as
an invariant adverse effect of either code change:

- Main `prior/baseline`, single 64 B, has P99/P99.9 adverse in two of three
  repeats. The new fixed-hash panel has those two tails adverse in one of four
  repeats. The earlier formal panel had both adverse in all three repeats.
- Main `prior/baseline`, concurrent 4 KiB, has a rate median of 0.989293 and two
  adverse repeats. The new fixed-hash panel has a rate median of 1.081215 with
  one adverse repeat. The earlier formal panel had three adverse repeats.
- The fixed-hash factorial control does not identify the lazy clock as an
  unconditional improvement: lazy-only 4 KiB P99.9 is worse in all four
  repeats, with median ratio 1.059402. Single-worker lazy-only P99.9 is worse in
  three of four repeats, median 1.103379. This does not prove that removing
  clocks physically creates tail latency; it limits adoption claims.
- Writev-only lowers CPU in all four fixed-hash repeats of both focused
  workloads. That establishes favorable observations in those panels, not
  complete five-workload validation or stable tail dominance. The factor is
  the inherited **four-frame** writev code, not a single-frame-only experiment.

The old run did not retain phase-correlated samples, precise sync durations or
hash topology. These cannot be reconstructed after the fact. The new source
controls and joint timings rule out some simple explanations, but do not justify
declaring one device, scheduler, hash or allocation mechanism the unique cause
of the old regression.

## What the joint stage observations do explain

The diagnostic file contains 12,000 measured calls per variant/workload and
separate warmup arrays. I independently flattened the raw worker arrays,
selected the top 120 calls by complete service time, and summed those calls'
own stages. Percentages below are fractions of the cohort's **summed wall
service time**, not CPU percentages, and are not assembled from independent
stage percentiles.

### Single worker, 64 B

All five variants have exactly 12,000 leaders, 12,000 one-frame batches, and zero
condition-variable waits. Thus follower coordination cannot explain these
observed single-worker tails. Among each variant's slowest 1%, the local
`sync_data` span accounts for **96.50%–97.41%** of summed service time.

For prior versus candidate in this one diagnostic execution:

| Stage | Prior mean μs | Candidate mean μs |
|---|---:|---:|
| Complete service | 186.233 | 186.761 |
| Encoding span | 0.777 | 1.098 |
| Frame preparation + write span | 6.662 | 6.419 |
| Local sync span | 177.513 | 177.852 |

The candidate's encoding span includes CRC; the prior's CRC is in its frame
span. Comparing encoding alone would misattribute work relocation. Even here,
the observations do not demonstrate a material net elimination of wall time.
They locate most slow-call time inside the synchronous persistence interval.
That interval includes kernel execution, blocking and possible preemption;
it is not a direct device latency or physical-media measurement.

### Four workers, 4 KiB

| Variant | Leaders | Frames/leader | Leader sync mean μs | Slow 1% precommit share | Slow 1% condvar wait share | Slow 1% local sync share |
|---|---:|---:|---:|---:|---:|---:|
| baseline | 5,563 | 2.1571 | 259.306 | 11.712% | 73.136% | 11.371% |
| lazy | 5,631 | 2.1311 | 285.511 | 7.335% | 74.142% | 16.737% |
| writev | 5,931 | 2.0233 | 264.874 | 11.676% | 69.000% | 17.123% |
| prior | 5,607 | 2.1402 | 259.259 | 16.319% | 68.679% | 13.487% |
| candidate | 5,565 | 2.1563 | 256.447 | 10.572% | 71.817% | 15.993% |

The same fixed key-to-shard map does not force identical group formation.
Actual mean batch size varies from 2.0233 to 2.1571. A follower's own sync field
is zero; its wait includes another caller's progress and lock reacquisition.
Condition waits occupy much of the observed slow cohort, but are not thereby
proven to be unnecessary coordination. They include the required wait for the
covering durable prefix, wakeup/scheduling, and mutex reacquisition. The data
lack thread CPU clocks and scheduler/device event correlation needed to divide
these components uniquely.

Precommit includes hashing, shard acquisition and callback execution. Clock
mapping and Operation construction are in the residual between precommit and
serialization. Leader frame spans include work for other callers. Consequently
these rows cannot be interpreted as equal one-transaction CPU work, nor may
committer_total be added again to its nested wait/write/sync stages.

The diagnostic execution is a separate intrusive ELF on the ablation guest.
Its favorable or adverse per-call timings cannot replace the normal panel or
retroactively supply phases for the old measurements.

## Host and filesystem boundaries that must appear in the report

The exact source is `environment` in each plan's `manifest.json`:

| Field | Main / lifecycle | Ablation / diagnostic |
|---|---|---|
| `environment.cpu.stdout`: Model name | Intel Xeon 6975P-C | AMD EPYC 7763 64-Core Processor |
| Exposed topology | 4 logical CPUs, 2 cores, 2 threads/core | 4 logical CPUs, 2 cores, 2 threads/core |
| `environment.uname.stdout`: host | `ip-10-0-136-90` | `runnervm3lb7s` |
| Kernel | `7.0.0-1018-aws` | `7.0.0-1020-azure` |
| `environment.filesystem.stdout`: source | `/dev/mapper/cow-root` | `/dev/sda1` |
| Filesystem | ext4 | ext4 |

Both `findmnt` outputs explicitly record:

```text
rw,relatime,discard,journal_async_commit,nobarrier,errors=remount-ro,commit=30,data=writeback
```

Sources: [main manifest](../evidence/formal/regression-main/manifest.json),
[ablation manifest](../evidence/formal/regression-ablation/manifest.json),
[diagnostic manifest](../evidence/formal/regression-diagnostic/manifest.json).
These mount flags and unverified underlying storage behavior are material
limits. The study exercises the actual guest filesystem and synchronization
APIs. It does **not** demonstrate physical power-loss durability, honest device
cache behavior or dedicated hardware. The preservation of logical sync-before-
publication and fault-recovery rules remains a source/test result, conditional
on the underlying system honoring the promised stable-storage operation.

**Fixed hashing is a control within the ablation/diagnostic panel.** Because
main and ablation execute on different CPU models, cloud guests and storage
paths, their different directions cannot be attributed solely to fixing hash
topology. Do not compare their absolute rates, pool their samples, or claim the
cross-panel change proves that randomized sharding caused the old regression.

## Competitors, lifecycle and memory: avoid overclaiming

The complete external results still do not support stable superiority over all
three controls. For example, main mixed50 candidate versus Kevy has median rate
41,431 versus 71,839 calls/s, total tick CPU 9.4 versus 7.9 μs/call, and P99.9
411.903 versus 251.903 μs. In 4 KiB writes, candidate has approximately comparable
median rate to Redis/Valkey, but P99.9 658.943 μs versus 498.175/486.655 μs.
These remain scoped successful-path comparisons with the inherited fault,
integrity and transport differences; they do not weaken Nazo's checks.

Kevy tx2 again has rare long calls outside a P99.9-only comparison. Strictly
above 100 ms counts are **32/22/32** across repeats, above 1 s counts **8/8/12**,
and maximum HDR upper endpoints are **2.816/5.637/3.020 s**. They are retained;
this review does not invent a scheduler or lock-fairness cause for them.

Twelve lifecycle runs confirm exact state after checkpoint and reopen, with
identical logical snapshot lengths across Nazo variants: **679,966 B** for
8,192 × 64 B values and **33,718,302 B** for 8,192 × 4 KiB values. Two repeats
of short checkpoint/reopen phases are not evidence of a general recovery
speedup; tick CPU is coarse enough to report zero for many small-value phases.
Checkpoint is quiescent, and recovery is warm-cache.

All memory figures are RSS/PSS **endpoints**, excluding kernel page-cache
footprint and transient peaks. The candidate/prior 4 KiB main median PSS is
4.6494/4.6533 MiB, a difference of roughly one 4 KiB page. It cannot support a
meaningful memory-efficiency claim. Nazo's lower process endpoints relative to
external controls also do not establish smaller peak or complete system memory.

## Minimal deliverable to F

Deliver the exact reconstructible candidate, its correctness/fault checks,
complete contrary evidence and source-level explanation as a research patch.
Keep the baseline as the production default. The directly useful adopted work
is the reproducible control/diagnosis and narrowed explanation boundary; there
is no verified new production performance improvement to promote from this
candidate. Lazy-only and writev-only also lack a complete favorable five-load
acceptance gate and should not be silently substituted as a successful result.

The remaining causal gap is specific: explain synchronous interval variation
and group/wakeup timing on the same host and matched topology with sufficient
off-CPU/device observations. It is not a mandate to introduce a new submission
protocol, compromise sync/atomicity, or repeat experiments until their signs
turn favorable.
