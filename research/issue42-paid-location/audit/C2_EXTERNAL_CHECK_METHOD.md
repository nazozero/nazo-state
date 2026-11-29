# Independent C2 external result-check method

This checker is written by the non-author source reviewer. It never executes
an engine and does not rerun a timing matrix. Its measured-source admission is
fixed at `a3afa0c9bb227fd829f8ea0b6c16d76f01847163`; later commits may add
results or audit documents while retaining exactly those measured file bytes.
The two checker files are outside the collector's measured source inventory.

## Invocation and sequencing

Prepare the source during timing, but wait until **all timing campaigns have
finished** before compilation, full replay or bulk validation:

```sh
python3 research/issue42-paid-location/audit/check_c2_external.py \
  --throughput research/issue42-paid-location/hardware/results/c2-external-throughput \
  --latency research/issue42-paid-location/hardware/results/c2-external-latency \
  --additional-throughput research/issue42-paid-location/hardware/results/c3-baseline-default-external-throughput \
  --additional-latency research/issue42-paid-location/hardware/results/c3-baseline-default-external-latency \
  --replay \
  --output research/issue42-paid-location/audit/c2-external-independent-checks.json
```

The final output path must be new. Raw observer receipts are read from each
manifest's recorded `--scratch` directory. Keep those directories until the
independent audit is complete. `--compact-only` permits a later archival check
after scratch receipts have disappeared, but explicitly lowers the reported
per-run binding evidence. The actual release ELF must remain available, or an
identical saved ELF must be supplied with `--binary`.

The two C2 directories require the complete six-engine, matched-16-shard matrix.
Additional directory pairs default to the separately authorized Baseline-only,
256-shard control and reconstruct its 48-row matrix from its manifest. These
flags can be omitted until those campaigns exist. The checker preserves shard
counts in every summary: C2's matched 16 guards must not be described as the
production-default Baseline. Optional `--additional-engines` and
`--additional-shards` explicitly declare another future control instead of
silently weakening C2 admission. Repeated flags support more than one pair.

Without `--replay`, the checker makes only structural, arithmetic, source and
binding checks plus cross-engine agreement. Its output explicitly says there
was no independent complete trace replay. That limited mode must not be cited
as the full replay result.

## Checks on every retained run

The checker reconstructs the exact declared Cartesian matrix and its shuffled
order from the manifest arguments, checks all three repeats and the full declared engine set,
and rejects missing/duplicate configurations or a mismatching completion hash.
It requires all four byte workloads, uniform/hot distributions, and 1/4 workers.
The actual operation count is taken from the manifest, including any deliberately
selected count within the collector's admitted range. P99.9 requires at least
100,000 operations per worker in the tail matrix.

Source checks compare the complete inventory with the fixed commit tree,
recompute every local file digest, and verify both the fixed admitted commit and
the manifest's actual commit contain those exact bytes. Both campaigns must
bind the same actual release ELF and measured source set. When raw receipts are
available, the checker independently compares each receipt's before/after ELF
digests, observer digest, exact captured report, preserved resources and logical
CPU mask. It does not treat the collector's `*_ok` flags as substitutes for
these checks.

For each measured and warmup phase it recomputes attempts, successful counts,
worker checksum sums, shadow read/write accounting, throughput from operations
and wall time, and mean CPU cores from process CPU time and wall time. It checks
the separately named coarse procfs delta and the endpoint memory arrays against
their underlying endpoints. Worker finish durations must fit inside their phase.
Phase CPU must be available for the admitted complete CPU comparison.

Every row must declare full-byte comparison at all configured keys, the expected
resident count and a valid written-key count. Corresponding six-engine rows must
agree on both phase shadows and all final-state fields except validation time.
Lifecycle and validation durations remain separately reported.

For tails it checks worker and pooled sample counts, nearest-rank/no-subtraction
method, nondecreasing P50/P95/P99/P99.9/max, the exact pooled maximum, and the
fact that a pooled quantile lies between the minimum and maximum worker quantile
at the same rank fraction. Raw latency samples are not retained by this campaign;
therefore the checker cannot independently sort them or reconstruct their exact
order statistics. Its report states that limitation.

## Complete independent replay without duplicate work

`c2_external_oracle.rs` uses only Rust's standard library and imports no measured
engine, benchmark Config, shadow function or Python smoke implementation. The
checker compiles it with Rust **1.100.0 / Edition 2024**, records its compiler,
source and ELF digests, then invokes it once per distinct tuple:

`(keys, payload width, threads, seed, hot flag, hot-key count, measured ops, warmup ops)`.

Each helper pass traverses the common key and operation-choice streams once.
It simultaneously derives the three write policies: never write, always write,
and write on the mixed-workload coin. Read and live-TTL read share the first
policy. Six engines and all four workloads reuse this one prediction. Both
warmup and measured phases contribute to the exact per-key written bitmap.

The helper then visits **every key and every expected payload byte**, including
the eight-byte identity, mutation marker, and full key encoding, to compute the
expected final state digest and written-key count. It predicts every worker's
reads, writes, checksum and trace digest, not just an aggregate sum. These exact
predictions are compared against every matching row. For the default two
matrices this traverses about 94.2 million worker operations rather than
replaying hundreds of engine rows independently in Python. Predictions are
cached only inside this audit invocation.

Before the large matrices, the helper's predictions are compared with all 96
oracle digests in the existing final author smoke receipt. These require only
four small unique traces. This crosscheck compares a separately written Rust
model with the prior Python expected-state model and actual debug-engine smoke
receipt. It is not a new engine execution and is not labeled as one.

## What the result proves and what it does not

With `--replay`, every reported state is checked against a complete independently
predicted workload endpoint. Actual engine bytes were compared inside the bound
executable; the audit receives that comparison result and state digest rather
than a dump of process memory. Timed reads intentionally consume only length
and endpoints, and repeated target overwrites are idempotent. This is exact
validation of the admitted observations and final state, not a general
concurrent linearizability proof.

The report retains every repeat's derived throughput, CPU per operation and
tail fields. Its convenience medians are medians of **run summaries**; no latency
samples or separate repeats are pooled. Endpoint/sampled/high-water memory
retain their original scopes. The audit does not establish allocator live bytes,
hardware instructions/cache events, physical isolation or universal rankings.

## Completed application

On 2026-11-29 the command above completed after all performance campaigns,
with all 672 rows and raw observer receipts checked. The accepted receipt is
[c2-external-independent-checks.json](c2-external-independent-checks.json):
163,158 checks, zero failures and 94,203,200 independently replayed semantic
worker steps. [C2_EXTERNAL_RESULT_REVIEW.md](C2_EXTERNAL_RESULT_REVIEW.md)
documents the exact scope, source/ELF binding, complete numerical summaries and
remaining limits.

Source admission was checked before the subsequently authorized pure formatting
of old Box/Arena exports. To reproduce the source check after later edits, use
the exact fixed Git source bytes and retained artifacts rather than substituting
the latest worktree or overwriting the accepted historical receipt. A rerun is
not needed to summarize that accepted result.
