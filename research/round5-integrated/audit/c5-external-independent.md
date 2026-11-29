# Independent C5 external numerical and report audit

## Verdict and authorship

All 120 raw rows, 40 aggregate configurations and all printed throughput,
tail and resource tables match an independent reconstruction. No measurement,
summary value or report-table correction was required. The negative ordinary
access conclusion is supported: arena-side's throughput-cost median exceeds
boxed-side's in each of the four worker/workload configurations, while the
three-run ranges do not establish a precise small causal regression.

The reviewer is the representation/math agent, independent of the external
measurement operator and campaign summarizer author. The reviewer did author
the C5 arena map. This is therefore an independent numerical/report audit,
not an independent source review of that same map. The latter remains in
`independent-c5.md` with its separate reviewer and source hashes.

The executed checker is [`c5_external_independent.py`](c5_external_independent.py),
adapted from the independent C4 reconstruction for the new fixed five-engine
plan. It imports no runner or campaign summarizer, and runs no benchmark,
compiler or hardware probe. Its machine-readable result, including the entire
recomputed summary, is [`c5-external-independent.json`](c5-external-independent.json).

## Exact evidence binding

| Evidence | Identity |
|---|---|
| Measured source | `a1d8df5bbb353763d6b5a298525d4c63bb06053f` |
| Independent checker SHA-256 | `017b1fddf5e4b78f86acd6b5d018e2cfb8c7a2cec4bb4491621dadcd5b8f5534` |
| Actual preserved external ELF | `57d4f787ef22d554a586429cfc8a6241bfa13f5250bf9949abd1c9cfb6a36d1f` |
| Throughput raw rows | `506c7354e7e9820de25b2df9fdf93355f2f9ca72878690fba1c82ef6bc44fbf3` |
| Latency raw rows | `298f20366e2a0ef1aca19eabf9d0290ee07d1391e5bd6c0abc8f6109701b0a95` |
| Published summary JSON | `4e2f2624efc6a143627cafc11699a235f5a4e98117dce17795fad9f0da82763d` |
| Published summary CSV | `60bc812663838fda22b0096751964dc2c80d3c1b2e9432e559733f48761ed58f` |
| Reviewed C5_EXTERNAL_RESULTS.md | `bd477b7b8c38cca468625d9ff91bc8f08711544eef7811248c67812cfedb97aa` |
| Operator accounting receipt | `7621a8ada34b2c4b4d852cfb5d52c97fdf284ecfc9f2d25c96d6ac2d217660bf` |

The actual archived ELF was read and hashed independently at
`/workspace/scratch/868b60a32ca6/evidence/c5-external-codegen/integrated-reference-bench-a1d8df5b`.
Every one of the 49 measured source hashes was compared with its Git blob
at the fixed source above. Both manifests agree, the current 49 files also
match, and the two passes name the same external and Valkey executables.
Runtime unchanged-binding flags and complete receipts were checked; this
does not turn a later file hash into a new observation during the run.

Reproduce only the arithmetic audit, after preserving those inputs:

```sh
python3 research/round5-integrated/audit/c5_external_independent.py \
  /workspace/scratch/868b60a32ca6/evidence/c5-external-codegen/integrated-reference-bench-a1d8df5b
```

The checker completed with exit code zero. The C5 numerical audit required no
failed execution or correction of a data-derived assertion. Its report-label
mapping and changed operator-receipt field names were adapted before execution;
no raw or derived measurement was edited.

## Independently reconstructed checks

The two modes remain separate. Each has exactly 60 rows: five engines, one
and four workers, read and mixed50, repetitions 0/1/2. Actual order matches
the manifest, with no missing or duplicate configuration. The full recorded
command-line options match the fixed C5 contract. Each row's actual variant,
engine, key count, payload size, shard request, memory mode, pipeline depth,
I/O thread count, maintenance setting and seed are checked. The seed is the
declared base plus repetition, not one identical integer across all rounds.
The unused reference candidate selector is `baseline`; the actual reference
engine is identified separately by the configuration.

All worker IDs, attempted/successful operation counts, errors, first-error
fields, finish times, row exit codes and timeout flags pass. All operation
errors are zero. Actual masks are `0` for one worker and `0-3` for four;
this is logical affinity, not physical reservation or verified topology.

| Mode | Rows | Measured operations | Separate warmup operations | Latency observations |
|---|---:|---:|---:|---:|
| Throughput without operation clocks | 60 | 606,000,000 | 3,000,000 | 0 |
| Every-operation latency | 60 | 15,000,000 | 3,000,000 | 15,000,000 |
| Total accounting | 120 | 621,000,000 | 6,000,000 | 15,000,000 |

Elapsed phase time and exact operation count independently reconstruct
operations/second and phase nanoseconds/operation. CPU is reconstructed from
the raw before/after process counters for the known client and, for Valkey,
the server. Their differences are added and divided by the matching phase
time; the checker does not trust the precomputed CPU ratio. The recorded
counter resolution remains 10 ms.

For RSS and PSS, the checker first adds the client and known server at each
matching endpoint, then takes the maximum of those two totals for that run.
It does not add maxima from different instants or use the generic wrapper's
incomplete descendant census. Whole-process `wait4` CPU is not substituted
for phase CPU. These endpoint values remain distinct from continuous peaks,
allocation traffic, bytes per record or native ownership retention.

For every configuration, the checker reconstructs all 14 metric groups:
observation count, median, minimum and maximum. All **560 metric aggregate
groups** match the JSON and CSV, including the deliberately empty latency
groups in throughput mode. It checks all **20 throughput, 20 tail and 20
resource configurations** in the Markdown tables, their complete coverage,
and every printed metric's rounding.

The per-run latency records have the correct total and per-worker sample
counts, ordered quantiles and aggregate maximum equal to the largest worker
maximum. Individual timestamp/sample vectors were not retained. The audit
therefore cannot independently reconstruct each within-run nearest-rank
quantile; it validates the retained per-run outputs and their aggregation.
Runs are not pooled and timer overhead is not subtracted.

## Checksum scope is explicit

There are 36 equal-prefix accounting groups:

- 12 throughput groups compare the four native engines on their identical
  5,000,000-operation per-worker prefix.
- 12 latency groups compare all five engines on their identical
  100,000-operation per-worker prefix.
- 12 throughput groups contain only Valkey's shorter 200,000-operation
  per-worker prefix and supply no cross-engine comparison.

All 24 multi-engine comparisons agree. The summary's historical-style field
name `equal_prefix_checksum_groups` is not interpreted as 36 independent
cross-engine tests. Checksums verify the consumed byte summary, not complete
state equivalence, arbitrary collisions or persistent recovery correctness.

## Numerical conclusion and its limits

The independently reconstructed throughput medians are:

| Workers | Workload | Arena-side ns/op | Boxed-side ns/op | Arena / boxed median ratio |
|---|---|---:|---:|---:|
| 1 | read | 55.7793378 | 54.9739086 | 1.014651 |
| 1 | mixed50 | 70.8333882 | 69.6078144 | 1.017607 |
| 4 | read | 33.7110270 | 31.4957405 | 1.070336 |
| 4 | mixed50 | 70.3816940 | 68.91286735 | 1.021314 |

These are ratios of descriptive medians from the current matched executable,
not paired confidence estimates or hardware constants. The complete report
retains every range, including the slow boxed four-worker read run. Baseline
leads the mixed medians and Kevy the read medians. Tail and CPU orderings vary
by condition; the report correctly avoids a universal tail/throughput ranking.

The screen uses ordinary access to existing immortal byte records. It does
not exercise the prepared arena coordinate or expiry-scan suppression. The
boxed replacement path already reuses its owner allocation. Consequently
these data do not measure removing an allocation on every SET, nor do they
refute a separately specified growth/allocation hypothesis. Large inline
payload movement, high-water sparse capacity and construction need their own
charged cases; none is supplied by small endpoint RSS differences here.

No C4 absolute time is used as a denominator for C5 improvement. Valkey's
transport/server work is part of its measured deployment path. Software CPU,
static instruction inspection and endpoint memory do not fill the missing
PMU, physical-isolation or topology fields. No native transaction, TTL,
owned-return or durability superiority over Kevy/Valkey follows from this
finite byte screen. These limitations remain in the audited report.
