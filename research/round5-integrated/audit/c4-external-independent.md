# Independent numerical review of the C4 external screen

Reviewer: `representation_math`, independent of the external measurement
operator and of `summarize_external.py` authorship. This review ran no
benchmark, compiler, campaign summarizer or hardware probe. It reconstructed
the reported values from the retained raw rows with
[`c4_external_independent.py`](c4_external_independent.py). The complete
machine-readable result is
[`c4-external-independent.json`](c4-external-independent.json).

## Verdict and actual checked scope

**All recomputed numeric aggregates and report-table values agree.** No raw
row, derived summary JSON/CSV value or measured result requires correction.
The review identified a checksum-group interpretation that is now clarified
as an explicit subsequent erratum below.

The checker validated all 144 rows against the predeclared configuration
product and each manifest's recorded run order. Both 72-row passes contain
all six engines, both workloads, one/four workers and all three repetitions.
The actual operation count, selected reference engine or candidate variant,
seed (`20261129 + repetition`), memory mode, pipeline, worker mask,
key/payload/shard configuration, zero operation errors, successful exits,
worker completions and source-binding flags agree. Throughput and timed
latency remain separate modes throughout the reconstruction.

| Checked object | Count or result |
|---|---:|
| No-operation-timer throughput rows | 72 |
| Every-operation latency rows | 72 |
| Distinct mode/engine/worker/workload configurations | 48 |
| Metric aggregates, including null latency metrics in throughput | 672 |
| Reported throughput configurations checked | 24 |
| Reported P99/P99.9 configurations checked | 24 |
| Reported CPU/RSS/PSS configurations checked | 24 |
| Throughput measured operations | 756,000,000 |
| Latency measured operations and retained sample count | 18,000,000 |
| Warmup operations across both passes | 7,200,000 |
| Operation errors / failed runs / timeouts | 0 / 0 / 0 |

For every metric, the independent code computes the observation count,
median, minimum and maximum from its three raw runs, then compares both
summary formats. It also checks coverage and duplicate omission for every
configuration in the CSV and each report table. Published table rounding
matches exactly; the full-precision JSON/CSV values agree within the stated
floating arithmetic tolerance.

## Resource derivation and latency limits

CPU is independently reconstructed from raw before/after process CPU fields,
adding client and server deltas where the server exists. The reported CPU
seconds, nanoseconds per successful operation and mean CPU ratio follow from
those fields and the phase duration. The recorded tick resolution is 10 ms;
ratios slightly above one for a one-worker phase are retained, not clamped
or interpreted as physical-core measurements.

For each memory endpoint, the checker adds that endpoint's client and server
RSS or PSS. It then takes the larger of the two paired phase-endpoint totals
for that run. This differs from adding each process's independent maximum.
The generic wrapper's incomplete process-tree peaks and whole-process wait4
totals are not used as phase CPU or total-memory measurements. Endpoint
observations remain endpoint observations, not a continuous peak or an
atomic global memory snapshot.

All 72 latency rows have exactly 100,000 samples per worker and 100,000 or
400,000 samples per run. Quantile ordering and aggregate maxima agree with
the retained worker records. The three runs' P50/P95/P99/P99.9/max aggregates
are reconstructed independently without pooling repetitions. Individual
operation timestamps are not retained, so this review cannot independently
recalculate a within-run nearest-rank quantile from its original sample
vector. The raw quantiles are inputs to the aggregate validation, not a
claim to have recovered missing timestamps.

The qualitative numerical conclusion is unchanged: Kevy has the lowest
read-throughput medians at both worker counts; Baseline has the lowest
mixed-throughput medians. Candidate four-worker read ranges overlap
Baseline's. Some reported service-quantile advantages coexist with long
observed stalls and do not establish throughput or service-level dominance.
Valkey includes its TCP/server deployment path. These remain exploratory
observations, not #35 physical admission or a full state-engine superiority
result.

## Subsequent checksum-scope erratum

The C4 archive was published at
`f2584d54191641e85e167a45b4dfaeb804cf7ccc` before this clarification.
There are **36 total equal-prefix accounting groups**, but their sizes matter:

| Mode/prefix partition | Groups | Engines in each group |
|---|---:|---:|
| Native throughput, 5,000,000 operations per worker | 12 | 5 |
| Valkey throughput, 200,000 operations per worker | 12 | 1 |
| All-engine latency, 100,000 operations per worker | 12 | 6 |

Every group is internally consistent, but only **24 groups compare multiple
engines**. The 12 Valkey-only throughput partitions provide no cross-engine
checksum agreement. The equal-budget latency pass does compare Valkey with
all other engines. This is an interpretation correction, not a changed data
point or a relabeled throughput prefix.

The operator updated `C4_EXTERNAL_RESULTS.md` and
`results/c4-external-validation.json` with an explicit post-archive note.
The historical raw rows and derived summary JSON/CSV remain unchanged. This
review also distinguishes the operator's summarizer/accounting work from
the present separate non-operator numerical check.

## Provenance checked

Both manifests point to source
`095bd6835349a3b89d384cc74752695ceefed2ff`. All **39** listed source hashes
match their exact Git objects at that commit. The two source manifests and
executable hashes agree. The archived actual external ELF was independently
hashed and matches the retained binary binding. Four current harness files
have legitimate subsequent C5 changes; the checker records them rather than
treating current source as if it were the measured C4 program.

| Bound artifact | SHA-256 |
|---|---|
| Throughput raw JSONL | `611ac3838df07dc7ed7444286081cb22acefde5f57f90648ff3668d4bfd9f17d` |
| Latency raw JSONL | `7a91f785c5395177a667bf85062f2fe14412d5e2ca7c40918f7931424f7adc4a` |
| Archived external ELF | `964c27756a1c5340ad58087f9b94912f804afab9bb624bee4a1f5b7de7141ca9` |
| Unchanged summary JSON | `94c90259d4b63bd39b66517cc57222cc628de2b7be3cf6f1d660e9eaa9a2b8f1` |
| Unchanged summary CSV | `9235424051e6eba177f76a2e4ba60e0e2a279e1593b384781ebc5b7810d0a97c` |
| Report after scope clarification | `71b682e3d0ea00a2ba872963211abcbc03f62b41a246d51abaf79354ccb6d705` |
| Independent checker | `cc2c5e2a7a42fbb86f848dfadb9c97c29849aa5589830bd620d8de2ee29486ce` |

Checker development preserved two reviewer-assumption corrections in the
receipt: the unused reference candidate selector retains `baseline`, and
the fixed driver increments the base seed by repetition. The actual engine
selection and seed rule were verified against the raw records and frozen
driver source; no data or numeric aggregate changed to accommodate them.

Reproduce this numerical audit, without rerunning any experiment:

```sh
python3 research/round5-integrated/audit/c4_external_independent.py
```

This verdict concerns retained accounting and scope. It is not independent
approval of this reviewer's own C5 arena source, a proof-kernel certificate,
permission to merge production code or evidence of hardware counters that
were unavailable.
