# C / #91: minimum Write contract

Base main: `5498d2ee9c779de99644a19342225681ce82d7e4`.
Branch: `research/c-write-contract`. No main merge or production promotion.

Implementation and exact contract: [docs/RELIABILITY.md](../../docs/RELIABILITY.md).
The compile-time selector adds no store fields, format, backend trait, background
thread, or Memory-core changes. Existing `DurableStore` names resolve to the Sync
specialization. Author correctness and 238 focused measurement processes are
complete; independent acceptance remains required. [Checkpoint](CHECKPOINT.md)
and [all seven-metric tables](TABLES.md) retain adverse results.

## Inherited evidence

- The full HTML “运行状态需要何种可靠性” was downloaded and read on 2026-12-02.
  SHA-256 `11d13020f2eca03354ca18ff74f280803703944bf4d6c264ba491b836878a199`.
  Source conversation `6b0fccd6-b89c-83e8-9ff5-d3cddc7cef85`. Its unrelated
  competitor fault experiments are inherited, not rerun or claimed as this work.
- [#69](https://github.com/nazozero/nazo-state/pull/69) source restored at
  `05972e0732ecd1a3b36aff8f5637c753fd45bc6e`; implementation identity
  `5729c1784b0f0784243f1eed4b6b7be11565305c`, same tree as measured `7d7c39bd`.
  Read its final report, policy panel and SIGKILL/suffix audit. Its early-publish
  `AsyncStore` + `wait_written()` differs from the new write-before-publish contract.
  The older full archive commit `abf083d2` remains unavailable from the fetched
  refs; neither the 60 policy cells nor earlier suffix experiments are repeated.
- [#49](https://github.com/nazozero/nazo-state/issues/49): independent ACK,
  dependent command admission and cross-log history counterexamples preserved.
- [#74](https://github.com/nazozero/nazo-state/issues/74): directory/file publication,
  whole-tail disappearance, valid old-history and CRC limitations retained.
  No device, preallocation or new backend experiments.
- [#75](https://github.com/nazozero/nazo-state/issues/75): inline service retained;
  no revival of rejected pools, I/O isolation or notification mechanisms.
- [#78](https://github.com/nazozero/nazo-state/issues/78): callback admission,
  rejected-value destruction and generic recovery limits inherited.
- [#90](https://github.com/nazozero/nazo-state/pull/90): AOF v2 lifecycle findings
  remain valid but that backend is not part of this candidate.

## Measurements

`run_panel.py` records four alternating AB/BA rounds, fixed randomized keys and
values, 256 ordinary secure-hash shards, 1/4 callers and 64 B/4 KiB.
`examples/reliability_probe.rs` adapts the existing closed-loop contract to the
three public API versions. No prehashed keys or special internal interfaces.
Each seed is shared within a pair; OS-generated hash seeds retain normal defaults.

Untimed and per-operation latency passes are separate. Throughput/CPU include
thread creation/join, final explicit barriers and any selected checkpoint cycles.
Allocation counts are a separate instrumented pass. End-of-window RSS/PSS are
resident snapshots, not sampled peak memory. Recovery wall time includes open and
full byte-for-byte comparison against the live state recorded before closing;
Drop time and total subprocess wall time are separate. No long-run stability claim.
The 12,288-operation Sync and 32,768-operation Write P99.9 are descriptive only,
below the historical 100,000-request acceptance threshold.

Maintenance uses eight overwrite/barrier/checkpoint cycles in each process.
Both barriers and checkpoints are deliberately charged; a host needing only
checkpoint's recovery point can omit the immediately preceding barrier. This
tests repeated real retirement, not a one-hour stability or disk-full guarantee.
`strace -f -c` includes setup, all children, final barriers and reopen; it is a
counting pass, not a source of uninstrumented performance numbers. Allocations
include the benchmark driver and maintenance as well as the engine.

Raw results and ELF/environment identities are in `results/`; no failed or
unfavorable row is removed. Do not compare absolute performance across hosts or
rank Write above Sync as though their intermediate ACK guarantees were equal.
