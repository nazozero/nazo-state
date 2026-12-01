# Independent measurement-contract audit

Review date: 2026-12-01. Engine candidate:
`925a0e7b12674ee8a19c16886a885c6c44a4b1a5`; strict/memory baseline:
`af3f425c13d345e168eddb91dec60ee53baee237`.

The reviewer read the benchmark, runner, analysis, frozen plan, official Kevy
configuration/reaper source, and existing validation receipts independently of
the harness author. The reviewer did not build binaries or run performance
loads. The review initially edited only this document and `AUDIT.md`; the
coordinator later requested the independent validation JSONs and the historical
stage wording correction in `COMPETITOR_SEMANTICS.md`.

## Current result status

The completed numerical audit preserves **419 valid original observations plus
one invalid original case**, **54 separate recovery observations**, and **four
separate lag diagnostics**, followed by **48 admission**, **30 component**, and
**eight 30-second complete-path observations**. All available valid observations pass the numerical
and recorded-contract checks. This does not make the interrupted 420-case
panel complete, certify the host's resource isolation, or prove pure-memory
performance non-regression. The original memory regression pairs contain
material unfavorable observations; the full ratios and interpretation are
reported in the final sections below.

The later A2 policy campaign adds **60 separately identified observations and
four new process-kill cases**. Its own source, ELF, prefix-budget contract,
independent arithmetic and original-byte crash audit are reported in the last
section; none of those records fill an A1 hole or change its population.

Machine-readable independent evidence:

- [validation/measurement-audit.json](validation/measurement-audit.json):
  original panel, 79,604 checks, 419 valid observations, exactly one preserved
  expected invalid case, zero additional discrepancies, and all 18 paired
  regression calculations.
- [validation/measurement-analysis-crosscheck.json](validation/measurement-analysis-crosscheck.json):
  another 23,885 checks comparing the independently calculated values with the
  frozen analysis's 419 process rows, 140 groups and 18 regression pairs; zero
  discrepancies.
- [validation/supplement-measurement-audit.json](validation/supplement-measurement-audit.json):
  13,808 checks for the separate 54+4 observations, with zero discrepancies.
- [validation/a1-followup-audit.json](validation/a1-followup-audit.json):
  50,636 checks for the separate 48+30+8 A1 observations and their analytical
  values, with zero discrepancies. Later A2 policy evidence is not included.

## Decision before formal execution

No remaining source-level measurement blocker was found after the v4 changes
described below. This permits the prescribed finite screen to proceed; it is
not a claim about its still-pending performance or hardware acceptance results.

The meaningful configuration issue was caught before any formal observation:
Kevy's default EverySec/No reaper also allowed automatic AOF rewrite, whereas
the plan excluded background checkpoints and Redis/Valkey explicitly disabled
automatic rewrite. The v4 harness uses the official
`with_auto_aof_rewrite_disabled()` builder, records all three disabled trigger
fields, and retains the default staging ring and normal background flush/sync
maintenance. The coordinating runner will rebuild both candidate and baseline
harness binaries; v3 functional observations are not formal ranking samples.

The coordinator subsequently started the frozen `screen-v4` campaign with the
following identities from `harness-build-v4/binaries.json`. The reviewer read
that manifest and the post-build source receipt; the latter matches the source
hashes listed below. Final numerical review will additionally check each
executed process receipt against these frozen ELF identities.

| v4 executable | SHA-256 |
| --- | --- |
| Candidate benchmark | `a50cb2dde7386191c53811410565bddb0c5bcae87f7c4d04b77f702e0f9ce8d3` |
| Baseline benchmark | `0cbd9be6d47430f8f35620b6355bec20461f889575e9665bcf10f945c1b12dc3` |
| Candidate process-kill oracle | `d6a69043c595d6869297b438218f1277b07332e4b079e05ebed02f556ef15877` |

The analysis now verifies count and CPU/rate algebra, checks separate read/write
histogram populations and their merged buckets, excludes invalid observations
from aggregates, carries both CPU qualifications into regression pairs, and is
included in the source receipt. These corrections do not change the engine.

## Reviewed source identity

The following hashes identify the source review snapshot. Build receipts and
each formal process's actual ELF hash must additionally identify what ran.

| Path below this directory | SHA-256 |
| --- | --- |
| `PLAN.md` | `b5faf010ef7404bbe0ce7a7af7c31e39f20e2849a9efed907da5f5bb909ea544` |
| `run.py` | `9eda756e65dfe98296325b7617fb77643b925d308a6f7a6357c11df168284510` |
| `analysis.py` | `8d9113cfc1b2ac12c6a95a4fcda3dfafd28bb19c298a71c0c05f403ea10bae90` |
| `bench/main.rs` | `d3375890d509066cbe6d0259d909a52567a76b550ec4c2168bfb38448a23b0eb` |
| `bench/engines.rs` | `e21fc2db3cfa3a6ad3dc300cbf760ba5eb7e60aec91319987996380c401d7201` |
| `bench/config.rs` | `f232eecee2ac1d257cf71f5b06dd89ffff73ae3fbee19e5b4a8af97c16a3dd73` |
| `bench/resp.rs` | `e19948e5e26c40bcaaebcdd1d926a6b2536e5fa5211c6c08513063a989a25e44` |
| `bench/crash.rs` | `d2097a2406abfc963329dab9d9967c3f652f45fa9df317761a8bfad6e8a53adf` |
| `bench/Cargo.toml` | `cca73abdd7e7c1e89a8cfcb6dfc52f93d4b123de960ede74ddd6c7149d907ffe` |
| `bench/Cargo.lock` | `92caa901b7bde89a9dbba45648eea1b93413e49c387c233f2fc71809cbf59788` |

`validation/toolchain-environment.json` has SHA-256
`6cd79ee7b7a6bee59a2179d8f44de960faa40028e87ab289295b6cb4ee48a487`.
Its actual command outputs identify Rust/Cargo 1.100.0, LLVM 23.1.5, GCC 14.2.0,
and an ext4 `/workspace` mount on `/dev/vdb`. The null cgroup quota field is
unknown information, not evidence of an unlimited or exclusive physical host.

`validation/preservation.json` has SHA-256
`fd63fd59f4a81a2b3c073b3bdcae25aa0062675b9edcf67f8fe93d431aa62128`.
It records identical original Store, Committer, and `Journal::append_batch`
bytes. The independent source audit in `AUDIT.md` separately checked that
the strict path was preserved.

## Frozen design and equivalence boundaries

Directly evaluating the pure `cases()` generator, without executing a case,
produced 420 unique identities: 144 core, 48 confirmation, 96 Kevy, 96 RESP,
and 36 regression observations. Each of three rounds contains 140 observations;
there are 210 throughput and 210 latency processes, all with a prescribed
2-second request duration. Round two reverses mode order. Regression candidate
and baseline processes are adjacent and use identical cell/round/seed/pass
keys; the order reverses in round two.

This is predetermined order control, not full randomization or proof against
time-varying host interference. Every process has its own fresh store directory.
The runner retains failures/timeouts and refuses to replace an executed case
with a new attempt. A resumed campaign must have an exactly matching plan.

| Compared path | What successful measured completion means | Restriction on interpretation |
| --- | --- | --- |
| Nazo Memory | Existing atomic memory API completes | No persistence claim. |
| Nazo strict Sync | Existing DurableStore returns after sync-before-publication | This is the preserved strong target. |
| Nazo Async | Memory operation and bounded owned-record admission complete | Its accepted result can precede WAL write and sync. |
| Nazo Write | Async operation completes, then its fixed prefix is written | Memory was visible before this wait; no power-loss confirmation. |
| Nazo async-sync | Async operation completes, then its fixed prefix sync succeeds | Durable acknowledgement does not retroactively create strict Sync's visibility contract. |
| Official Kevy 7.0.0 | Official memory/No/EverySec/Always API return | Default 4 MiB per-shard staging for No/EverySec differs from a volatile heap queue; no cross-shard crash-equivalence ranking. |
| Official Redis 8.12.0 / Valkey 9.2.1 | The actual RESP reply for the configured policy | Deployment control including client/server/transport; not a common-protocol embedded-engine ranking. |

The four-caller RESP process and its server inherit the same four-CPU affinity
budget. This is not four CPUs for each actor or a dedicated disk. Worker API
calls are monomorphized Rust adapters for the embedded engines; RESP uses one
TCP connection per worker and one request in flight. Transport serialization,
socket scheduling and value copies are real deployment costs in that control.

Redis/Valkey startup uses owned child PIDs, verifies the peer's INFO process ID,
and reads back appendonly, appendfsync, rewrite, maxmemory and directory
settings. `--save ""` disables scheduled snapshots. They use no eviction,
transparent reconnect, or automatic AOF rewrite. Kevy memory/Always use manual
maintenance because this workload has no TTL; No/EverySec retain background
maintenance required by their actual persistence policy. This explicit
configuration is not a claim that every product default is unchanged.

## Wall and CPU windows

`bench/main.rs` finishes initialization, a policy-specific drain, and full
initial payload verification before starting the request window. Workers create
and touch histogram storage before the ready barrier. The coordinator samples
server CPU, process CPU, and the shared start time immediately before releasing
workers. The request window ends after receiving completion records from every
worker. It then drains the accepted persistence prefix and samples a second
wall/CPU endpoint before full final verification and result serialization.

For each successful process the contract is:

\[
N = N_{read}+N_{write},\quad
Q_{request}=N/T_{request},\quad
Q_{drained}=N/T_{drained}.
\]

\[
C_{request}=\Delta C_{client}+\Delta C_{server},\quad
CPU/op=C_{request}/N.
\]

The same sum and denominator apply to the drain-inclusive CPU result. The
client clock is `CLOCK_PROCESS_CPUTIME_ID`, covering caller threads, the Async
writer, Kevy maintenance, and the benchmark's own monitor. RESP server CPU
comes from process-wide `/proc/PID/stat` user plus system ticks. Server PID and
CPU-clock parsing were read directly; the field offsets account for the
parenthesized process name.

The endpoints are successive clock/proc reads around the same barrier/window,
not simultaneous hardware latches. Server counters have `_SC_CLK_TCK`
resolution. The 50 ms CPU qualification is explicitly carried into the
analysis and both sides of regression pairs; it is not a guarantee of a stated
percentage measurement error. Initialization and result JSON/histogram
aggregation are excluded. Worker connection destruction can finish just after
its completion message; the request metric is API work through completion,
not process startup/shutdown CPU.

Workers read the stop flag once per 64 attempts. The coordinator checks the
duration around a 20 ms receive timeout. Already entered work and finite
stop-check overshoot are included in the **actual** measured wall time used
for rates. Neither a nominal 2-second denominator nor only the fastest
worker's completion time is substituted.

The CPU includes unsuccessful admission attempts. No failed or rejected
operation is added to the accepted denominator. Pure throughput passes avoid
per-request clock reads; latency is measured in separate processes, so the
latency pass does not silently determine the throughput ranking.

## Work, rejection, and role accounting

The generator assigns ordinary keys to one caller each, chooses the fixed
read/write decision sequence, and flips that caller's complete value version
only after success. Every successful replacement therefore changes the full
payload; a rejected attempt does not advance the generator. The shared-key
transaction replaces one common key and one caller-owned key in one call.
Its byte setting is per value, and it writes two values per accepted operation.
It is not #66's distinct-key/shared-shard workload.

The measured path never retries `WouldBlock`. It records rejected count and a
separate rejection latency distribution. Only initialization may drain and
retry a pure set, outside the measured window. Other errors invalidate the
process and remain in raw evidence.

For successful processes, the independent numerical audit requires:

- attempted reads equal completed reads;
- attempted writes equal completed writes plus rejected attempts;
- worker counts sum to the process counts;
- accepted operations equal completed reads plus completed writes;
- each latency role's sample population equals its own completed/rejected count.

`mixed50` denotes approximately 50/50 **attempted** roles. If Async rejects
writes, its completed population is more read-heavy. The analysis separately
reports writes/second, rejection fraction, and accepted write fraction.
Comparing total completed mixed operations or aggregate CPU/op without these
populations would change the work contract. No-loss offered-load capacity is
not established by a closed-loop run with rejected admissions.

## Backlog and final completion

Async status is sampled with the memory monitor and at the request endpoint.
The byte bound charges queued plus in-flight allocation capacity; the record
bound is separate. Observed maxima are labeled sampled maxima and are not
proof of an unsampled transient high-water mark. Source/tests establish the
hard admission invariant; raw status can verify that the exercised states are
consistent with it.

At the end of all callers, Async `finish()` confirms that fixed accepted
prefix. The recorded drained state must have accepted = written = durable and
zero retained bytes/records. Every successful measured Nazo set or transaction
creates one frame, so accepted-ticket growth between initialization and request
completion must equal measured successful writes. The final drain must not
create further accepted tickets.

Kevy uses its official `fsync_aof()` for the final fence. Redis/Valkey No and
EverySec use a clearly labeled post-window control: switch appendfsync to
Always, perform an ordered sentinel SET after all clients' successful replies,
then restore the original policy. This is an explicit drain measurement, not
a native No/EverySec barrier or a claim about each earlier reply. The same
drain is used after initialization and its original policy is restored before
measurement. Existing strict Sync and RESP Always have already confirmed each
completed write, so their drain is a no-op.

Both request-only and drain-inclusive results must be retained. A short run
that ends with pending records cannot establish sustainable storage throughput
merely from early acknowledgements. The finite 2-second screen is useful for
this implementation decision, but does not by itself characterize long-run
device equilibrium, rewrite cycles, or hard durability-time bounds.

## Memory and latency populations

RSS and PSS are read approximately every 20 ms, with before/after snapshots.
For RESP, analysis takes the maximum **same-observation sum** of client and
server, rather than adding maxima from unrelated times. RSS sums can include
shared pages twice; PSS provides the corresponding apportioned measurement.
These are sampled resident-footprint observations including harness storage,
not an allocator-only engine-size measurement. The blocking final drain is
not continuously sampled; the following snapshot is included. A true transient
process high-water mark cannot be inferred from these samples.

Each thread keeps three HDR histograms with three significant digits. Every
accepted read/write and every rejected attempt is timed in a latency process;
throughput/lag processes must have empty operation histograms. Read and write
buckets must sum exactly to the combined accepted histogram.

The source of pinned `hdrhistogram` 7.6.0 was read: for these positive quantiles,
the target rank is `ceil(q * count)` and the reported value is the containing
bucket's highest equivalent value. Raw bucket upper bounds and populations
therefore permit an independent P50/P95/P99/P99.9 recomputation. P99.9 is
published only when that **role in that process** has at least 100,000 samples;
raw sparse quantiles remain explicitly separate. A median with fewer than all
three qualified rounds retains its qualification count. This threshold is a
population rule, not a confidence interval or an estimate of physical disk
tail latency.

## Analysis and paired inference

The revised analysis checks config fields against the plan, recomputes
throughput/drain/CPU algebra from raw counts and windows, validates role counts
and histogram merges, and prevents a failing row from entering aggregates.
It preserves raw files, explicit errors, and unqualified CPU warnings. It
reports each metric's available population and all prescribed repeats rather
than replacing an unfavorable run.

Regression pairs use the same panel/work/threads/bytes/pass/round/mode key and
divide candidate by baseline per pair. They are not ratios of unrelated
medians. Both CPU qualifications are attached to the pair. Existing memory
and strict Sync paths must be evaluated from these regression pairs; changing
the Async contract cannot satisfy the preserved strong target by definition.

The source receipt now includes `analysis.py`. Formal review must still check
actual ELF hashes in case receipts against the build receipts, server versions
and settings, frozen plan identity, and the source-before/source-after hashes.
A runner recording a hash is evidence to verify, not an automatic assertion
that a later changed executable remained identical. No need to rerun a
performance sample arises solely from independently recomputing its raw JSON.

## Independent numerical recheck status

Before formal execution, the reviewer independently recomputed all 24 existing
v3 functional raw outputs (17 mode paths plus seven additional paths), including
four latency processes and 96 histograms. Worker/process count sums,
attempted/accepted/rejected identities, wall/CPU/rate algebra, every recorded
P50/P95/P99/raw-P99.9/max value, P99.9 qualification, and Async ticket growth
matched with zero discrepancies. This validates the raw schema and independent
recomputation method. It does **not** promote v3 smoke timing into a formal
sample, certify its now-changed Kevy rewrite setting, or replace the v4 build.

The originally planned 420 observations were interrupted after 230 complete
results. Their first independent recheck and resource-event analysis are
recorded below, followed by the final 419-observation, supplemental, and lag
audits. Each continuation and supplementary phase retains its identity.

The process-kill oracle is reviewed separately by the semantics reviewer.
`AUDIT.md` contains this reviewer's independent four-case syscall evidence read.
Neither oracle is physical power-loss certification. No inherited host's
performance samples are pooled into this screen.

## Original screen-v4: 230 complete observations and resource interruption

The coordinator reported an ENOSPC interruption at original case 231,
`kevy-r2-write-t4-b4096-kevy-no-throughput-candidate`, and runner exit 120.
The reviewer inspected the preserved original files under the shared timing
lock. Case 231 has a zero-byte stdout and zero-byte receipt, with no preserved
stderr or usable benchmark JSON. Its benchmark child exit code, completed
operation count, measured wall/CPU, and persistence outcome are unknown. The
runner's reported exit is not substituted for a benchmark child exit code.
This case has **no valid performance observation**.

The first 230 cases retain complete stdout, stderr, and receipt files. Cases
232–420 had not produced observation files at the audit snapshot. The original
plan therefore contains 230 complete observations, one invalid attempted case,
and 189 unexecuted cases, not 420 successes. No original file was overwritten by
this audit.

### Event identity and timing boundary

The reviewed resource-event file is `results/RESOURCE_EVENT_ENOSPC.json`,
SHA-256 `922e6d851ec33ea825e8d273162adcdeee8aa2566d9d2b7e9484470042373f40`.
The original `screen-v4/plan.json` SHA-256 is
`2f3d42980d5a0054b3c323d3d23b5832a27698eb6d79db1d5ccd9f36fce9f346`.

| Recorded or observed boundary | Unix time, nanoseconds |
| --- | ---: |
| Case 230 complete receipt `after.time_ns` | 1796093363026932250 |
| Case 231 latest generated-data file mtime | 1796093366380402673 |
| Case 231 empty stdout mtime | 1796093366393672874 |
| Case 231 empty receipt mtime | 1796093366397673649 |
| Cleanup-window lower bound supplied by event record | 1796093403499739904 |
| Cleanup-window upper bound supplied by event record | 1796093407631737664 |
| Event-record observation timestamp | 1796093554413620092 |

Before cleanup of the generated case directory, its 770 regular files occupied
5,438,939,377 logical bytes and 5,441,032,192 allocated bytes. The reviewer
obtained these values from file metadata, without reading or replaying the
large AOF data. These retained bytes are evidence of the interrupted resource
state, not a throughput estimate. The event record states that only owned,
reproducible older compiler caches were removed, without taking the timing
lock, to relieve the ENOSPC condition.

No complete case among the first 230 overlaps the event record's supplied
cleanup interval. Its lower bound is about 40.47 seconds after the last
complete receipt and about 37.10 seconds after the empty case-231 receipt was
created. However, this interval was reconstructed from changed directory
mtimes with a two-second margin, without a pre-action timestamp bracket. It
does not prove the exact full duration of cleanup, identify when storage first
became full, or establish that earlier measurements had ample free space.

The frozen runner did not record per-case free-space margins, free inodes, or
device queue state. All 230 cgroup quota/stat/memory-limit receipt fields are
null. Consequently, the evidence cannot support a retrospectively precise
"space pressure started at case N" exclusion rule. Nor does it support
discarding all preceding cases merely because a later case exhausted space.

### Independent numerical recheck of the first 230

A separately written, read-only recomputation held
`/tmp/nazo-state-round5-timing.lock` throughout the audit. It performed **48,016
checks with zero discrepancies**, covering 920 histogram objects, of which 256
were nonempty. All 230 process receipts report return code zero and successful
benchmark JSON, all stderr files are empty, and every actual ELF hash matches
the frozen candidate or baseline identity. All 230 CPU windows meet the stated
qualification threshold.

The audit checked schema/config/defaults and worker identities; worker and
process role counts; attempts, successes and rejections; actual wall/CPU/rate
and drain equations; histogram ordering, populations, merged read/write buckets,
every P50/P95/P99/raw-P99.9/max and P99.9 qualification; Async ticket growth,
monotonic prefix order, healthy state, admission bounds, sampled maxima and
complete final drain; and Kevy/RESP version and rewrite settings. These checks
validate numerical consistency and the recorded contract, not absence of
unrecorded environmental pressure.

| Original complete observations | Count |
| --- | ---: |
| Core | 96 |
| Confirmation | 32 |
| Kevy | 58 |
| RESP | 32 |
| Regression | 12 |
| Throughput / latency | 116 / 114 |

The fixed identity of the 690 audited input files is
`b7a63ef0d73979e7f2f749f08e8dabf8e04b99bb44d79cc152919f3a3f9eff82`.
To reproduce this aggregate digest, select each of the first 230 planned case's
stdout, stderr and receipt; hash each file's bytes; sort their paths relative to
`screen-v4` lexicographically; concatenate UTF-8
`relative_path + TAB + lowercase_sha256 + LF`; and SHA-256 the concatenation.
This digest does not include subsequently added analysis or supplementary
results.

### Observed variation and what it does not establish

There is meaningful cross-round variation that must remain visible. The
following ratios compare the same original case definition in round two with
round one; they are diagnostic observations, not a causal ENOSPC model.

| Kevy case | Round-2 / round-1 accepted rate | Round-2 / round-1 CPU/op | Additional observation |
| --- | ---: | ---: | --- |
| EverySec, 1 caller, 4 KiB, throughput pass | 0.522 | 1.955 | Drain falls from 0.37965 s to 0.15924 s. |
| EverySec, 4 callers, 4 KiB, throughput pass | 0.703 | 1.391 | Drain is 0.17207 s then 0.18431 s. |
| EverySec, 1 caller, 4 KiB, latency pass | 0.394 | 2.855 | P99 ratio is 0.569 despite a lower completed rate. |
| No, 1 caller, 4 KiB, throughput pass | 0.872 | 1.368 | This differs from the EverySec change. |
| Memory, 1 caller, 4 KiB, throughput pass | 0.948 | 1.060 | This control is much steadier. |

Some other controls improve rather than decline. There is no uniform temporal
degradation that locates the first resource-pressure event. The whole-guest
`/proc/stat` iowait fraction across each receipt's broader launch/exit window
has median 2.93% and maximum 13.53%; the maximum is case 96, well before the
interruption. Cases 229 and 230 show 11.61% and 8.80%. These counters include
other activity, are not the benchmark's request CPU window, and do not measure
disk capacity or identify the cause of a slowdown.

The first 230 observations remain numerically valid recorded observations with
an explicit unmeasured-space-margin limitation. Keeping their unfavorable
values is required. If the research requires an interpretation invariant to
unknown space pressure, it should present this interrupted phase separately
or conduct a separately preregistered sensitivity check, rather than delete
only the slow cells after examining their results.

### Minimal supplementary comparison and continuation

The interrupted local comparison block is Kevy `write/4/4096`, throughput,
round-two seed. Its Always and EverySec members completed as cases 229/230;
No failed as 231; Memory was unexecuted as 232. The smallest complete new
within-Kevy comparison is therefore **four supplementary processes**, one per
policy, with the same seed and settings, under the restored resource gate.
They need new identities and an explicit supplementary-phase label. Original
229/230 remain in the original evidence, and original 231 remains invalid.
Selecting only a new No value to complete the old round-two block would hide
the environmental discontinuity.

If the supplementary block is used for a precise cross-engine conclusion,
the corresponding Nazo cell needs its chosen contract's same-phase anchor;
old Nazo observations are not newly adjacent pairs simply because their
round/seed labels match. The remaining unexecuted original cases can be
continued with a separately identified runner and resource receipts, retaining
their original-plan mapping. Continued, repeated, invalid and unexecuted cases
must stay distinguishable in counts and tables.

The new runner's free-space gate should operate before each process, preserve
the measured filesystem identity and byte/inode margins, and reserve enough
space to retain result/error receipts if the child fails. Deleting only the
owned generated data after recording its metadata is compatible with this
measurement contract. The failed directory's roughly 5.44 GB allocation is a
lower observed resource requirement, not a proven maximum for another faster
run. A gate that is merely greater than zero would not address this event.
All cleanup, rebuild and analysis activity must again cooperate with the
shared timing lock. No v4 benchmark/source mutation is required for this
continuation policy.

The coordinator subsequently selected a larger, fixed supplementary block:
`recovery-v4`, `write/4/4096`, nine Nazo/Kevy modes, two independent passes and
three prescribed rounds, for 54 observations. The 189 originally unexecuted
cases are being continued separately, followed by these 54 and four lag
diagnostics. The coordinating message explicitly keeps original case 231
invalid and does not fill it with a supplementary result. This phase separation
is consistent with the recommendation above. These later outputs were then
audited as described next; no new performance activity was started by this
reviewer.

## Final audit of the original panel and frozen analysis

The independent original-panel audit is fixed by SHA-256
`ddad1694d0ee14d3a4c85b79ea3f7e79c44c52aa5b32e63a2a3d562d1e1c4e2f`
for `validation/measurement-audit.json`. It records every input-file hash,
every valid observation, per-round regression ratios, and the sole expected
invalid case. The 230 original observations' earlier 690-file digest remains
unchanged. The resumed controller's completion records 189 newly executed
original cases, no controller error, and unchanged frozen source inputs.

| Original-panel category | Final valid count |
| --- | ---: |
| Core | 144 |
| Confirmation | 48 |
| Kevy | 95 |
| RESP | 96 |
| Regression | 36 |
| Throughput / latency | 209 / 210 |
| Before interruption / resumed original | 230 / 189 |

There are 1,676 histogram objects, 465 nonempty. All 419 available observations
meet the stated CPU-window qualification. The raw count, histogram, memory
maximum, prefix, source/version and rate/CPU checks produced zero unexpected
errors. Original case 231 remains an empty preserved stdout/receipt and is
explicitly excluded from every numerical population. The audit deliberately
sets `original_panel_complete=false`.

The separate frozen-analysis crosscheck recomputed every corresponding process
row field, group population and median/minimum/maximum, and paired ratio from
the independently audited raw values. It matched 419 process rows, 140 groups,
and all 18 regression pairs, with zero discrepancies in 23,885 checks. The
frozen analysis reports exactly the expected case-231 parse failure; the audit
does not conceal it by treating 419 as a completed 420.

The restored resource controller checks free bytes under the shared lock, then
releases that acquisition before the unchanged `run_case` acquires the lock
again. As recorded in `results/RECOVERY_CONTROLLER_NOTE.json`, this is a
preflight check with an acquisition gap, not an atomic capacity reservation.
Its recorded successful checks and unchanged measurement identity are useful
evidence, but the document does not claim a stronger same-lease space gate.

## Regression findings: preserve unfavorable pairs

All ratios below are candidate / baseline within the same prescribed
workload, pass, round and mode. Throughput above one is favorable; CPU and
latency below one are favorable. Both sides of all eighteen pairs have
qualified CPU windows. Each candidate/baseline pair belongs to the same
interruption phase, even though round one and later rounds span different
phases.

| Throughput-pass cell | Round 1 rate ratio | Round 2 | Round 3 | Median rate ratio | Median CPU/op ratio |
| --- | ---: | ---: | ---: | ---: | ---: |
| Memory `write/4/64` | 0.8944 | 1.3867 | 0.6998 | 0.8944 | 1.1223 |
| Memory `mixed50/4/64` | 0.9374 | 1.1304 | 0.8562 | 0.9374 | 1.0638 |
| Original strict Sync `write/4/4096` | 1.0282 | 1.0467 | 1.1045 | 1.0467 | 0.9585 |

The complete throughput-pass CPU ratios are respectively:

- Memory write: 1.1223, 0.7228, 1.4191.
- Memory mixed: 1.0638, 0.8866, 1.1703.
- Strict Sync write: 0.9585, 0.9814, 0.6938.

The independent latency pass also retains its unfavorable tails:

| Latency-pass cell | P95 ratios, rounds 1/2/3 | P99 ratios, rounds 1/2/3 | Qualified P99.9 ratios, rounds 1/2/3 |
| --- | --- | --- | --- |
| Memory `write/4/64` | 1.3791 / 1.4712 / 0.5177 | 1.0475 / 1.1575 / 0.4878 | 1.1760 / 1.1141 / 0.5765 |
| Memory `mixed50/4/64` | 1.1577 / 1.0474 / 1.0379 | 1.0488 / 1.0024 / 1.0000 | 1.1134 / 1.0000 / 0.8274 |
| Strict Sync `write/4/4096` | 0.7926 / 0.9919 / 0.8132 | 0.8087 / 0.9278 / 0.7285 | None; both populations are below qualification |

This screen **does not establish pure-memory non-regression**. The memory
write and mixed throughput medians are below baseline and CPU/op medians are
above it; the write ratios also change direction substantially across rounds.
The mixed P95 is unfavorable in all three latency pairs. Those observations
remain in the result, rather than being dismissed as noise or replaced by the
favorable round. Strict Sync has favorable throughput and CPU ratios in all
three throughput pairs and favorable P95/P99 in this latency panel, but that is
a finite observation, not a new universal strong-path acceptance claim.

The unchanged core/committer source demonstrates that no new persistence
branch was added to Memory or strict Sync. It does not prove identical runtime
cost in the compiled whole harness. A known confound is visible directly in
`src/store.rs`: the default `Store::with_shards` creates `RandomState::new()`.
The fixed generator seed controls requests, **not** each process's randomly
keyed hash or key-to-shard placement. With 64 live keys and 256 shards, caller
contention topology can therefore differ between paired processes. That is a
plausible source of variation, not evidence that it caused any particular
negative ratio. Guest scheduling, binary layout and device behavior also were
not separately identified here. Three repeats cannot separate these causes.

Accordingly, the implementation may be handed to F with preserved semantics
and this complete evidence, but a statement that the memory performance gate
has passed would exceed the data. Any later directed diagnosis must retain
these results and its own new preregistered identity.

## Separate recovery and lag audits

`validation/supplement-measurement-audit.json` has SHA-256
`6c960ca6d0f9b7de7f2f3184031fce60fc62cf504371a6d89214696fb869a54d`.
Its 13,808 checks validate all 54 `recovery-v4` observations and all four
`lag-v4` observations, including 232 histogram objects. All 58 use the frozen
v4 candidate ELF and meet the CPU qualification. Controller completion/source
records are consistent; every recorded space preflight passed. Minimum
recorded preflight free bytes are 7,688,421,376 for recovery and 7,688,192,000
for lag, subject to the preflight-acquisition limitation above. The 54 recovery
observations remain separate from the original missing case.

The four lag diagnostics sample a fixed accepted prefix and wait for its
remaining durable confirmation. The independent audit checks that each
captured ticket covers the preceding status sample, stays within the final
accepted prefix, and is durable by the following status observation. It also
recomputes the following order statistics from each retained sample.

| Async diagnostic | Samples | Median remaining confirmation | Sample P95 | Largest observed remaining confirmation | Median fence-capture cost |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 caller / 64 B | 80 | 4.087 ms | 7.183 ms | 25.963 ms | 210 ns |
| 4 callers / 64 B | 78 | 4.509 ms | 12.030 ms | 24.909 ms | 220 ns |
| 1 caller / 4 KiB | 55 | 10.824 ms | 42.479 ms | 69.349 ms | 251 ns |
| 4 callers / 4 KiB | 57 | 11.590 ms | 42.805 ms | 76.758 ms | 210 ns |

The maximum sampled lag is 4,096 records in both 64-byte cases and 2,043
records in both 4-KiB cases. These figures are bounded-backlog observations,
not durability deadlines. The sampling observer waits and thereby changes
its own cadence. It records time remaining **after** a prefix capture, not a
complete acceptance-to-durability timestamp for every request. None of these
medians, sample P95s or maxima is a hard RPO or worst-case persistence bound.

## Directed host-admission source review

During the continuation the reviewer also read
`admission-followup/backpressure.rs`, `generate.py`, and `analysis.py`, without
compiling or running them. No source-level blocker was found. The adapter
waits only after a `WouldBlock` API call has returned, so no store guard spans
the wait. It retries only this harness's fixed pure SET and deterministic
two-Put closure, with unchanged inputs; it does not add generic `FnOnce`
retry to the engine. The outer logical latency covers all attempts and waits,
and the generator advances its value version only after eventual success.

Its worker retry counters correctly distinguish logical requests from
physical admission attempts/rejections. The analysis validates those equations
and explicitly states that fail-fast accepted-only latency and complete host
logical-request latency have different populations. Generation checks the
frozen v4 source hashes and uses one separately identified ELF for both modes.
This source review does not yet claim that the new 48 observations, component
controls, or longer complete-path observations have passed numerical audit;
the separately completed numerical audit follows below.

## Final A1 follow-up audit: admission, components and 30-second windows

The independent `validation/a1-followup-audit.json` SHA-256 is
`7e36b8430c6fb6985f6c62938dd0b173cfe5fd5cd48067e52fb53380f0a49ec6`.
Its 50,636 checks produced zero discrepancies. Every phase retains its own
plan, raw records, source and executable identities. The full-engine portions
contain 224 histogram objects; all source, outcome, count, CPU/wall, HDR,
worker, role, admission and observed-prefix checks passed. The comparison
with admission analysis also reproduces all 24 host/fail-fast pairs.

| A1 follow-up | Valid / planned | CPU qualified | Scope |
| --- | ---: | ---: | --- |
| Admission | 48 / 48 | 48 / 48 | Two modes from one new ELF; three prescribed rounds. |
| Original WAL components | 30 / 30 | 30 / 30 request and drained | Encoded frames; two-second target or byte cap. |
| Sustained complete path | 8 / 8 | 8 / 8 | Four modes, separate 30-second throughput/latency passes, one each. |

The admission ELF is
`23d73bcf1e149e848dbc71f7ff66f6ea144a1d8d1024c293fbfb87715ee93005`.
The component ELF is
`280e126ccf545c188cf333ffcfc0e16653d1ceb11396ef22648945b07d1d0506`.
The sustained Memory/strict Sync/fail-fast modes use the original frozen v4
candidate, while its Host mode uses the separate admission ELF. This deliberate
identity difference is retained; the sustained observations are not presented
as a new paired three-round ranking. Admission and sustained controllers both
check free space inside the same lock acquisition that covers their case.

### Admission gains have an explicit tail tradeoff

The following medians are of the three prescribed **per-round ratios**, Host /
fail-fast. They do not divide two independently selected aggregate medians.

| Cell | Throughput-pass accepted rate ratio | Throughput-pass writes/s ratio | Throughput-pass CPU/op ratio | Latency-pass write P99 ratio | Latency-pass write P99.9 ratio |
| --- | ---: | ---: | ---: | ---: | ---: |
| Write / 64 B | 1.252 | 1.252 | 0.275 | 0.468 | 9.300 |
| Write / 4 KiB | 1.477 | 1.477 | 0.477 | 1.821 | 3.203 |
| Mixed50 / 64 B | 0.446 | 1.180 | 0.812 | 1.477 | 11.029 |
| Shared-key transaction / 64 B | 0.974 | 0.974 | 0.966 | 1.054 | 1.091 |

The 64-byte pure-write P99.9 ratios are unfavorable in all three repetitions:
9.300, 13.514 and 7.325. The 4-KiB pure-write P99 is also unfavorable in all
three. One 4-KiB throughput pair is 0.870, despite the favorable median; all
three shared-key transaction throughput pairs are below one. These are
preserved tradeoffs, not a universal host-policy improvement.

Physical rejected attempts remain charged to CPU. Host final logical rejection
is zero in these successful cases, but its internal retries are separately
counted. Its latency includes all those attempts and prefix waits, while
fail-fast latency contains only accepted calls. Mixed50's completed read/write
population also changes, which is why writes/s is shown separately. These
facts prevent interpreting the table as equal-population latency dominance.

### Component arithmetic and interpretation

The thirty component processes report 21,910,285 accepted and freshly replayed
frames, with 349,150,711 rejected attempts. The independent audit verifies the
recorded exact length equation `file_bytes = 8 + accepted * (payload + 20)`,
frame counts, cap arithmetic, direct sync counts and all rate/CPU equations.
Three cases reach the byte cap. Source and dependency identities match the
component build receipt and original production files.

Full payload and replay assertions run inside each component executable before
its successful JSON result. The generated WAL directories were subsequently
removed by the runner. This independent audit therefore verifies those raw
receipts and the source path; it does **not** claim a second independent replay
of disposed WAL bytes. Identical payloads check content/count completeness,
not unique-ticket identity or all possible ordering errors.

The source review in `COMPONENT_AUDIT.md` remains applicable: Direct borrows a
pre-encoded payload; Async clones an owned payload for each attempted
admission. Their difference cannot be subtracted to obtain isolated queue or
encoding cost. Thread setup is included, backend/timer shutdown and reopen
validation are outside measured endpoints, and memory values are before/after
snapshots. Per-producer cap quotas may reduce active producers near the cap.
No component quantile is an API tail-latency measurement.

### The eight longer observations

All eight complete-path observations finish their prescribed 30-second request
window and final drain. The table joins separately named throughput and latency
passes for readability; no row pretends those columns came from one process.

| Mode, 4 callers / 64 B | Drained successful writes/s | Drained CPU ns/success | Throughput-pass logical rejection | Latency-pass P95 / P99 / P99.9 |
| --- | ---: | ---: | ---: | --- |
| Memory | 37,723,792 | 105.0 | 0 | 0.230 / 0.431 / 0.912 µs |
| Original strict Sync | 5,483 | 32,822.7 | 0 | 1,210.367 / 2,496.511 / 6,217.727 µs |
| Async fail-fast | 601,565 | 5,626.5 | 80.81% | 1.812 / 14.103 / 71.487 µs |
| Host backpressure | 855,481 | 1,648.4 | 0 final logical rejection | 1.342 / 17.535 / 507.647 µs |

The Host throughput process still records 24,313 internal rejected/retried
admissions; they are not removed by reporting zero final logical rejection.
The longer strict-Sync latency process has 167,104 accepted writes, enough for
its own combined write-role P99.9. This qualification cannot be transferred
back to sparse two-second processes or to each caller separately.

The request-only and drained rates are close in these observations and every
Async final prefix is fully durable. They establish complete fixed-window
accounting with a final drain, not an unlimited-run equilibrium, bounded WAL
disk growth, a durability deadline, or a generally optimal admission policy.

### Follow-up check of the case-231 archive statement

The coordinator retained the full failed-case data in
`validation/enospc/failed-case-data.tar.zst`, 813,271 compressed bytes. This
reviewer checked its compressed-byte SHA-256 as
`5cb1b5055d4dc69239ff99d6b00d100ca8300fc04a6efedf60bec8e9a4248e80` and read
`recompression.json`. That receipt records byte-identical decoded tar streams
for the original gzip and zstd forms, SHA-256
`7fd7308d9f8e1ff7b4c8b718a62deb401c930fc83c5ff248e1e1d2cb3258f334`.
The reviewer did not decode the approximately 5.44 GB archive again. This
archive is additional preserved failure evidence; it does not restore the
lost benchmark stdout, receipt, ACK count or timing for original case 231.

## Separate A2 policy measurement contract

The later A2 core is independently frozen at
`7d7c39bd55708e81141c93fc29c9494973ffaa5e`; its source and recorded correctness
gates are reviewed in the separate A2 section of [AUDIT.md](AUDIT.md). The
reviewer read `SYNC_POLICY_FOLLOWUP_PLAN.md` and all four private Python files
before formal execution. No remaining source-level measurement blocker was
found. This decision is permission to assess the fixed evidence, not a
performance conclusion or replacement for A1's memory/strict-Sync gates.

The new generator reads exactly seven original benchmark inputs plus the
original controller and analysis from the preserved v4 source tree. Their nine
hashes are checked before generation. It modifies only the private harness
adapter and its external path dependency, not an engine copy or the frozen A1
files. Both policies share one new ELF and one reviewed core. The before/after
build manifests identify all original, generated, controller and core inputs.

| Frozen A2 input | SHA-256 |
| --- | --- |
| Benchmark ELF | `da1d13259c4018e56e35d142a9bf2cf1c1a79473ea34bf32c6f9398d56d3230c` |
| Crash oracle ELF | `245eef962de2d61ab58d5c4a93996bf8fc8e1b883808fd4603aaf1ccd4b483fe` |
| `SYNC_POLICY_FOLLOWUP_PLAN.md` | `6c5e216ac2aeebc82338434df912630c451643e6d6cf337600229cf480479705` |
| Policy generator | `a8e4a1d6ee956c7a43cedb03dfb2c4af853c3ade17c06c32c998431793660628` |
| Policy controller | `f7d69b954ac7b209c098542132bbf7fc063960f28de9dbe342aaf758c6d0d5b5` |
| Policy analysis | `4fd389de566ad39f9e95c2f2e72880a103407bbb38c3be06048547911b8ac3e0` |
| New crash controller | `c8d973450fd6e82869abe7b07f7c28b39e8ab049aea8176cfe9149789eae6b28` |

The sixty observations are fixed as five cells: Write with one/four callers
and 64/4096-byte values, plus Async acceptance with four callers and 64-byte
values. Each has two policies, independent throughput/latency processes, and
three two-second rounds. The second round reverses policy order. No Host retry,
mixed read population, queue retuning or additional cell is introduced. The
reviewed source keeps all rejected attempts in CPU/success, retains complete
write and rejection histograms, and uses each observation's own 100,000-sample
P99.9 gate. Paired ratios are within cell/pass/round, with both CPU qualifications
retained; observations are not pooled with v4 or the admission follow-up.

Policy observations use passive `status()` only during the request window.
The explicit final `finish()` remains outside the request-only endpoint and
inside the drained CPU/wall endpoint. The policy analysis checks EachBatch
pending records as A−D and OnBarrier pending records as A−W at every recorded
status. It keeps both gaps rather than limiting OnBarrier's A−D to the queue
size. OnBarrier must retain its initialized D throughout this ordinary-write
window and reach A=W=D after final drain. A reported flat D is the absence of
an engine durability acknowledgement, not evidence of what the OS physically
wrote back or a finite maximum loss age.

The new controller checks the same 6.5 GiB free-space threshold after acquiring
the shared lock and retains that lock through each original `run_case` setup,
request window, drain and fresh-data cleanup. A failed/partial observation is
preserved, never substituted into the planned identity by a retry.

Four separately named OnBarrier process kills use Async/Write at targets
257 and 4097. The writer's D must remain zero and each Write acknowledgement
must be covered by W. The new controller waits for process exit, records all
original directory bytes, makes a complete pre-recovery snapshot, and opens
only a separate working copy for recovery. It rechecks the unchanged snapshot
and original inventories afterward. Its frame scan checks magic, complete
length/complement/CRC and original trailing bytes, and explicitly does not
claim independent payload decoding. The independent result audit will decode
those transaction payloads and compare them with the external ACK ledger.
These are additional original-tail observations; they do not retroactively
change the earlier twelve cases or establish physical power-loss behavior.

At this contract-freeze point the ten short functional shapes are reported
complete and the sixty formal observations have started. Their numerical
results and four new crash records remain outside the completed A1 totals
above until the following independent audit is completed.

### Completed A2 independent numerical review

The sixty formal observations and their final explicit drains all completed.
Under the shared lock, this reviewer independently recalculated every raw
observation's worker/role counts, successful and rejected populations, request
and drain-inclusive wall/CPU algebra, CPU qualifications, 240 complete HDR
histograms, sampled RSS/PSS maxima, status-prefix chronology, policy-specific
credits, and final durable prefix. The review also checked all frozen input
hashes, both actual ELFs, controller source identities, four-CPU budget and
sixty same-lease free-space checks. The smallest recorded preflight free space
was **7,216,553,984 bytes**, above the fixed 6.5 GiB gate.

The independently calculated values match every field of the published sixty
process rows, twenty aggregate groups, thirty same-round policy pairs and ten
paired summaries. All sixty formal CPU windows qualify. All prescribed values
are retained; there are no missing or substituted A2 performance observations.
[validation/a2-measurement-audit.json](validation/a2-measurement-audit.json)
contains **60,991 checks with zero discrepancies**, with SHA-256
`f3e1ec38143913cbd47b45f2630ce2acfc6fdf11ac9c7eeaea3f5bd2a05e3104`.
The ten short functional shapes are excluded from these sixty observations.

The following values are **medians of three OnBarrier/EachBatch same-round
ratios**, not ratios of unrelated medians. Throughput and CPU come from the
throughput pass; P99 comes from the independently timed latency pass.

| Confirmation / callers / value bytes | Request throughput ratio | Drained throughput ratio | Drained CPU/success ratio | P99 ratio |
| --- | ---: | ---: | ---: | ---: |
| Write / 1 / 64 | 24.479 | 24.392 | 0.275 | 0.053 |
| Write / 4 / 64 | 18.030 | 17.885 | 0.363 | 0.075 |
| Write / 1 / 4096 | 13.929 | 13.371 | 0.390 | 0.089 |
| Write / 4 / 4096 | 8.066 | 7.509 | 0.649 | 0.109 |
| Async / 4 / 64 | 1.516 | 1.467 | 0.607 | 1.911 |

All twelve prescribed Write throughput pairs favor OnBarrier in both request
and drain-inclusive rate and CPU/success. The drained throughput ratio ranges
are 21.225–25.829 for one caller/64 B, 17.113–18.485 for four callers/64 B,
9.658–17.502 for one caller/4096 B, and 7.431–7.967 for four callers/4096 B.
The ordinary API completion level within each pair is Write, while the later
background retention policy deliberately differs. This supports removing the
unrequested per-batch sync cost for this explicitly selected contract on these
finite cells. It does not replace strict Sync or demonstrate an indefinitely
disk-bounded workload.

The Async result has a material contrary tail finding. Although its three
throughput pairs all improve, **all three independently timed latency pairs
have worse P95, P99 and qualified P99.9**. The median ratios are respectively
2.326, 1.911 and 1.778; the P99 range is 1.374–9.608. These remain accepted-only
latencies under fail-fast admission, with different rejection fractions.
The throughput-pass median rejection fraction falls from 79.77% to 65.46%,
but that does not make the measured tail a successful-eventual-request latency
or establish universal latency improvement.

All EachBatch Write latency processes are below 100,000 accepted writes, so
there is **no qualified Write P99.9 policy ratio**. OnBarrier's one-caller/64 B
P99.9 median of 190.463 µs uses two qualified rounds out of three; its
one-caller/4096 B population qualifies in none of the three rounds. The two
four-caller Write cells qualify in all three OnBarrier rounds. Qualification
is preserved per observation and cannot be borrowed across those populations.

The independent status checks find OnBarrier D remains at the initialized
prefix throughout all thirty ordinary request windows, then reaches A after
explicit finish. Throughput-pass median end gaps A−D are 112,320, 298,560,
64,064 and 116,416 records in the four Write cells, and 1,986,414 records in
Async. The corresponding median final drains are 6.538, 16.636, 84.357,
150.270 and 69.883 ms, all included in the drained ratios above. The live
owned-memory queue still stays within its byte/record limits. Small process
RSS/PSS changes do not account for or bound kernel dirty-page memory, and the
finite measured end gaps are not maximum future loss windows.

### New A2 original-byte crash evidence

The reviewer separately verified the four new cases in
[validation/a2-crash-audit.json](validation/a2-crash-audit.json), **317,217
checks with zero discrepancies and 69 input hashes**, SHA-256
`57b013f48fb89e62e5cbc19394519e8c935b0a75bb4d09973e1cf1447708c2c6`.
The full transaction/ACK and pre-recovery snapshot findings are detailed in
the A2 section of [AUDIT.md](AUDIT.md).

Across the four prescribed cases, 9,188 complete external ACKs and 9,192
original complete transaction frames are verified. Every case preserves all
observed ACKs and additionally recovers exactly one unacknowledged transaction.
All original/snapshot file hashes match, both Put payloads of every frame are
independently decoded and verified, and the recovery working copy equals the
original complete frame prefix. Every D remains zero. Every original WAL tail
and incomplete JSON fragment is empty. These are process-kill observations
with OS cache retained, not new physical power-cut or nonempty torn-tail tests.
Signed ACK-versus-signal timestamps are preserved and are not death-time ages.
