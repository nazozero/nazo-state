# Independent numerical validation: protocol and accounting

Status: **SOURCE PREPARED; FULL VALIDATION NOT YET RUN.** This file and
`scripts/validate_screen_independent.py` must be published before execution.
No completed benchmark will be rerun.

## Exact operation after source publication

```sh
python research/round2-complexity/scripts/validate_screen_independent.py
```

The audit reads the original `build-screen.json`, `screen.manifest.json`, all
228 `screen.jsonl` rows and all 228 compressed `screen.samples.jsonl` records.
It exclusive-creates `evidence/numerical-validation.json`; it never edits its
inputs or invokes `screen`, Cargo, Rust, Z3, or any hardware measurement.
On any failed assertion it exits without a success result. Inspect that exact
failure, checkpoint the correction, and rerun only the numerical validator.
An existing result is preserved; use `--stdout` for an independently reviewed
repeat validation without replacing evidence.

## Independent reconstruction

The validator does not import either producer script. It enumerates finite
subsets using combinations and integer binomial coefficients instead of the
Rust mask-filter and Lucas-parity construction. It rebuilds each of the 36
unique traces, checks its oracle digest and final vector digest against all
variants, independently computes the SplitMix stratum offsets, decodes every
canonical unsigned-varint sample and verifies its SHA256. Read/write labels,
all sample positions, counts, and nearest-rank P50/P95/P99/P99.9/max must agree.

Lazy costs use the closed-form write-prefix relation: after W writes, the
pending length is zero if W=0, otherwise `1+(W-1) mod limit`. Active flushes are
`floor((W-1)/limit)` for W>0. Hence active flushed entries plus the final pending
entries equal W exactly. This is independent of the producer's mutable pending
counter loop and includes the final drain. Query scans sum the pending length
at each read. The query-word and hint-update counts include explicit initial
hint formation, support preparation, and the remaining final-maintenance work.
They are source-model counts, not hardware events. The ledger separately
records raw XOR RMWs, update-side support indices, group owner-table lookups,
lazy append/application counts and lazy coefficient evaluations; a query's
payload/hint word count does not include the separately counted log scan.
Vector-header access and compiled instructions are not reconstructed.

## Accounting correction identified during preparation

`screen.rs` times `store.drain()` but not `drop(store)` or `Shape` destruction.
The historical raw evidence cannot yield a destruction-inclusive data-structure
lifecycle time. A full-lifecycle value therefore remains **unmeasured/null**.
The whole-child wall/CPU envelope includes process completion and broad setup,
validation, formatting and I/O; it cannot isolate this missing component.
Whole-child CPU summaries retain that scope and are never normalized or
relabeled as hot-loop CPU cost.

GroupParity retains no runtime Shape, but its constructor uses Shape for mask
lookup and legality checks. A support-setup total charging only eager/lazy
would omit this actual group preprocessing. The validator charges the recorded
Shape construction to eager/lazy/group in its required-support measured
subtotal. It also preserves an all-executed measured subtotal charging Shape
to every variant, since every recorded executable invocation constructed it.
Neither subtotal is relabelled as a complete lifecycle measurement.

The primary descriptive denominator remains `active_ns + drain_ns`. All
constructor, support and child-process timings stay visible. All three
repetitions are retained; the report takes the median of each run's metric and
retains its range. A median of run quantiles is not a pooled percentile.

## Evidentiary limits

The actual historical binary is not retained; matching recorded binary hashes
is a provenance consistency check, not a rebuild. Source hashes are verified
against the exact original C5 commit. Successful per-slot assertions are
retained, but per-read raw values and final vectors were not emitted; the
64-bit digest is not a collision-free proof. Vector capacities are
source-reported, with allocation overhead/RSS absent. Shared-host timing and
sampled tails remain exploratory. No PMU, exclusive-hardware or complete-engine
claim follows from this validation.

`main` keeps Shape alive for every variant. A zero reported required runtime
Shape capacity for direct/pair/group/nazo does not mean zero actual process
Shape allocation. Neither a peak-memory total nor an RSS estimate can be
reconstructed by summing the two capacity fields.
