# P9 independent software CPU profile review

## Result

**All four fixed benchmark invocations completed their state oracle, but none
produced CPU stack samples. No source-level CPU hotspot attribution is available
from this panel.** The sampler, report and script commands all returned zero;
those exit codes do not establish sampling capability.

The earlier admission `perf stat` probe did report `task-clock:u` and page-fault
counters. Event counting and recording stack samples are separate capabilities.
The four fixed recording attempts below establish only that the commands were
accepted and the benchmark children completed; every `perf report` stderr says
`data has no samples!`, and all four `perf script` outputs are empty.

## Frozen plan and execution

- [PLAN.json](../results/profiles/PLAN.json), SHA-256:
  `ef40c6a1cba1771741eca16e6d1fe9a2aea4cff2c90d4bce6c617e8e6cfdaaa5`.
- Normal ELF SHA-256 before and after every invocation:
  `dd6584fc801e25758501fe09fc68af32aeab5a24343fb7f0acc94755e3fa0df0`.
- Source/ELF relationship remains the independently frozen
  [normal binding](../validation/FROZEN.json); no frozen source or ELF was edited.
- Sampling event `cpu-clock:u`, requested frequency 199 Hz, DWARF call graph with
  8192-byte stack dumps. No alternative event, higher rate, longer replacement,
  or favorable rerun was introduced after observing empty outputs.
- Order: ordinary F8, ordinary candidate, shared-shard-pair candidate, then F8.
- Each full `perf record` child, `perf report`, `perf script`, lossless compression
  and restored-byte verification held `/tmp/nazo-state-round5-timing.lock`.
  Every subprocess inherited the lock descriptor through `pass_fds` so a controller
  death would not immediately release the descriptor held by its live child.
- The complete fixed set finished in one attempt per job. There is no queued,
  unstarted or pending suffix and no live profiler process.

The ordinary case is `bytes point uniform`, eight workers, 500,000 calls per
worker, 80% reads / 20% writes, 64-byte payloads, 65,536 keys and 256 shards.
The native case is `pair-point shard`, eight workers, 100,000 calls per worker,
50% ordinary point reads / 50% two-key transactions, Vec64, 65,536 keys and 256
shards. Here `shard` means different keys sharing the same pair of distinct
physical shards (0 and 1), not all keys in one physical shard.

| Fixed job | Completed calls | Oracle | record/report/script exits | Raw perf.data bytes | Stack samples |
|---|---:|---|---|---:|---:|
| ordinary F8 | 4,000,000 | correct | 0 / 0 / 0 | 2,788 | 0 |
| ordinary candidate | 4,000,000 | correct | 0 / 0 / 0 | 2,852 | 0 |
| shared-shard-pair candidate | 800,000 | correct | 0 / 0 / 0 | 2,852 | 0 |
| shared-shard-pair F8 | 800,000 | correct | 0 / 0 / 0 | 2,852 | 0 |

Total: **9,600,000 completed public calls, four correct oracles, zero available
stack samples**. These four instrumented invocations are diagnostic records;
they are not additional repeats of the formal normal-performance panel.

## Observed diagnostics and limits

All four recording stderr files contain:

```text
Failed to read max cpus, using default of 4096
libperf: Miscounted nr_mmaps 0 vs 1
WARNING: No sample_id_all support, falling back to unordered processing
```

Each subsequently reports 0.000 MB captured. Each report command emits the
explicit no-samples error, despite returning zero. Script stderr is empty and
its full output is zero bytes. The longest fixed recording invocation lasted
12.351424686 seconds including the instrumented benchmark process, so the
empty-record finding is not limited to the shortest two invocations. This does
not identify which kernel, virtualization, perf-ring or sampling mechanism caused
the absence of samples. No unsupported causal diagnosis is inferred from the
warnings alone.

With no samples, this panel provides no self-time percentages, no trustworthy
hot function list, no stack/category counts beyond zero and no source mapping.
It cannot quantify lock admission, cache coherence, allocator, hash or futex CPU
shares. User CPU samples would not themselves measure off-CPU waits or explain
an individual P99/P99.9 latency even if recording had succeeded. Older P8/CI
profiles were not transferred to this new source identity to fill the gap.

The records' benchmark throughput/CPU fields are preserved as raw output, but
are not used here to claim performance improvements. Recording spans whole
process setup, warmup, measured work, validation and teardown, rather than only
the timed worker loop. The separate formal panel controls normal-performance
claims.

## Preserved evidence and independent reproduction

[STATE.json](../results/profiles/STATE.json) and the per-job `RECEIPT.json` files
retain exact commands, lock/measurement timestamps, return codes, ELF hashes,
raw-data hashes and oracle summaries. Each job directory also contains:

- Complete `benchmark.stdout.json` and every command's stderr.
- Complete `perf-report.txt`.
- Lossless `perf.data.xz`, preserving the original perf.data bytes.
- Complete `perf-script.txt.gz`; decompresses to an empty file because no samples
  were output, not because stack data were discarded.

[ANALYSIS.json](../results/profiles/ANALYSIS.json) verifies all four receipt/plan
bindings, unchanged ELF identities, complete-call arithmetic, no-sample errors
and compressed evidence roundtrips. Its file manifest binds the preserved inputs
and outputs by SHA-256. The analysis script only re-reads saved artifacts; it does
not launch workloads or perform another sampling attempt.

The raw perf.data archives are retained even though they contain no samples, so
future inspection can independently verify this capability gap. This is a
recorded measurement limitation, not a completed CPU attribution result.
