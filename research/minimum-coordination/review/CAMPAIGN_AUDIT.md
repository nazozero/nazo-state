# Independent campaign audit

**Passed.** The independently implemented `audit_campaign.py` checks the retained
data without importing or calling the runner's `metrics`/`summarize` functions,
recompiling the harness, or rerunning a benchmark. The machine-readable receipt
is `CAMPAIGN_AUDIT.json`.

## What was checked

| Item | Result |
| --- | --- |
| Coverage and schedule | All 390 planned processes, 14 conditions, 130 condition/backend/pass groups, three repetitions per group; seeded order, rotation, and alternating pass order reproduced. |
| Original stdout | All 390 SHA-256 values match. Each local gzip decompresses to the exact same stdout bytes as the lossless XZ archive. |
| Exact histograms | 780 distributions, 1,789,650 nonempty histogram bins, 56,760,000 timed operation samples. Sorted unique nanosecond values, positive multiplicities, role counts, all five order statistics, and empty-role nulls checked. |
| Completed work | Read/write counts independently reconstructed from the 100-operation periodic role rule and each worker's fixed operation count. |
| Raw rate/CPU fields | All 1,170 six-decimal output fields exactly equal the independently calculated and rounded formulas. |
| Summary | All 15,870 numeric min/median/max cells and 690 null fields exactly match independent recomputation. No tolerated numerical mismatch. |
| Checksum coverage | 114 rows with independently reconstructable per-worker checksums and 24 pure hotspot write rows with reconstructable checksum sums pass. Other mixed concurrent checksums depend on unrecorded interleavings. |
| Time and process consistency | Phase/lifecycle/full timer nesting, thread CPU versus process CPU, child wall/process scope, worker bounds, and total latency time versus worker intervals checked. |
| Source and executable | All 22 campaign source files match working files and source-commit blobs; all 21 admission source files match. Git tree, admission, recorded compiler, and actual local ELF match. |

Source commit: `5caadf003f938fecbd262fdb0e618f2c823fde15`.
Source tree: `3bcefe63f40728f16f441614216c738e4e256148`.
ELF SHA-256: `8b0152f01a27795ffac54ecb020f949044ddfef04835faf5809b6f5e1c120676`.
Retained archive SHA-256:
`f91132302d121b60a031cc410d81bf36a0eb4c2ceff3ca005378fc7c49ba43a5`.
Canonical per-child stdout hashes, rather than gzip compressor bytes, define
lossless equivalence.

## Critical comparisons confirmed

The following numbers are medians from the **throughput** pass. Each CPU ratio
divides candidate median phase CPU ns/op by the corresponding Baseline median;
it is not derived from throughput or nominal core count.

| Condition / candidate | Baseline M operations/s | Candidate M operations/s | Throughput ratio | CPU ns/op ratio |
| --- | ---: | ---: | ---: | ---: |
| `pair_hot4` / Stack | 0.797799 | 0.472814 | 0.592648 | 1.671741 |
| `pair_hot4` / Fair | 0.797799 | 0.059094 | 0.074071 | 6.355839 |
| `pair_hot4` / Inline | 0.797799 | 2.719548 | 3.408815 | 0.842426 |
| `hot_read8` / Inline | 9.400999 | 190.194205 | 20.231276 | 0.031505 |
| `hot99_8` / Inline | 6.732754 | 23.957799 | 3.558395 | 0.187869 |
| `hot90_8` / Inline | 5.050077 | 5.812518 | 1.150976 | 1.159097 |
| `hot50_8` / Inline | 4.451321 | 2.765253 | 0.621221 | 2.823736 |
| `hot_write8` / Inline | 4.443553 | 3.888915 | 0.875181 | 1.680996 |

The Stack allocation reduction is real, but this campaign does not justify its
default adoption: hot-pair throughput median fell 40.7%, while CPU/op rose
67.2%. Baseline hot-pair throughput spans **0.672544–3.642725 M operations/s**;
Stack spans **0.406789–0.789768 M operations/s**. Preserve these ranges. Three
repetitions with this Baseline spread cannot establish a universal slowdown
law or identify the cause from allocation counts alone.

Fair unlock also fails this hot-pair adoption test. That does not mean it is
slower under every condition: single-thread pair medians are close, and all
comparisons remain in the receipt. Inline's favorable results under several
fixed mixed workloads likewise cannot erase the hot50/hot-write CPU regressions.
Hot90 is a concrete instance of higher median throughput with higher CPU/op.

## Interpretation boundaries

- **Short phases and start dispersion.** Phase durations span 5.187–1,530.756 ms;
  32 phases are below 10 ms, including 11 throughput phases. In run 245,
  Parked hot99 throughput has a 7.671 ms maximum worker start lag within a
  25.002 ms phase (30.68%). Run 17, Baseline churn throughput, has a 3.827 ms
  lag in 12.493 ms (30.63%). Start lag is included in the phase clock. Fixed
  completed work and finite worker completion also mean overlap can decline
  before the last worker finishes.
- **Latency is fully timed within its pass.** Every operation in the latency
  pass contributes to an exact histogram; throughput operations have no
  per-operation timer. The histogram order statistic is
  `floor((n - 1) * q)`, zero based. Positive read/write sample counts span
  8,000–800,000 per run. Hot99 writes have only 8,000 samples, leaving eight
  observations strictly above the reported p99.9 rank. The three per-run
  percentiles are summarized by median/min/max; they are not pooled
  percentiles or confidence intervals.
- **Percentile and worst observed latency can disagree.** For example,
  Inline hot50 has a median read p99 of 22.375 microseconds versus Baseline's
  24.531 microseconds, but its median per-run read maximum is 64.013 ms versus
  15.998 ms. These exact histograms support the distinction; they do not
  establish a server tail bound or explain scheduler/cache causes.
- **Clock scopes differ.** Phase includes coordinated start, worker operations,
  and joins. Lifecycle adds terminal validation and Store drop; full lifecycle
  also includes Store/native-value setup, worker preparation, and read warmup.
  Small transition/clock gaps are retained rather than forcing component sums
  equal: lifecycle gaps range 865–78,873 ns, setup/full gaps 673–409,673 ns.
  Independent oracle/key construction and final histogram/report production
  are outside these engine clocks. Child process CPU includes them.
- **Memory is process memory.** RSS/PSS and private dirty pages include native
  payloads, tables, allocator behavior, thread state, and, on latency passes,
  preallocated sample buffers. Buffers and oracle data still live at the
  after-Store-drop sample. These values are not a coordination-only footprint
  or an allocator census.
- **Reported correctness versus independently observable state.** The frozen
  harness asserts all terminal per-key versions and full native payload content
  before printing `correct:true`. All 390 runs completed that gate. Stdout does
  not contain the full terminal table or mixed-operation schedule, so this
  arithmetic audit cannot independently replay those states. The separate
  semantic/exactDrop tests supply additional lifetime evidence.
- **Environment and binding.** Logical-CPU pinning success is recorded; physical
  exclusivity and NUMA placement are not established, and PMU data are unavailable.
  Hash binding is not a reproducible-build proof. These fixed-work observations
  do not establish steady-state service performance or bounded fairness.

## Reproduce the audit

From the repository root:

```sh
python3 research/minimum-coordination/review/audit_campaign.py --output /tmp/nazo-campaign-audit.json
```

The archive alone suffices for all numeric checks. Existing gzip copies are
also checked but need not be restored. The script checks the executable when
present and records `actual_local_elf_checked`; add `--require-binary` to make
its absence a failure. The original audit used that option. It never executes
the ELF or modifies any campaign input.
