# Native complete-path harness review

Reviewer: Q-restoration / retirement-census agent. The reviewer did not author
the engine optimization, original F7 harness or R8 runner. After identifying a
coverage gap, the reviewer implemented the requested native transaction
replacement lifecycle stage, so review of that addition is not independent of
its author. The separate Python evidence replay is an independent implementation
of the recorded trace/quantile/arithmetic checks. This is internal cross-review,
not external certification.

## Reviewed sources and qualification result

- R8 native `src/main.rs` SHA-256:
  `1d1cae829760ddbeed2f64845b15d5f96352502df0e5e64fd863d02096c5bd80`.
- Engine `src/store.rs` SHA-256:
  `7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae`.
- Baseline is the unchanged `306d40af` Store, shared from the F7 research
  directory; F7 is the exact `ac8f724` Store exported into `control_store.rs`.
  It includes transaction location reuse, atomic TTL summaries and rejected
  candidate Drop. F7 does not silently mean the older transaction-only control.
- The modified lifecycle path passed all nine release smoke cases:
  baseline/F7/candidate × scalar/owned64/inline4096, n=128, 256 shards. Each
  process verified 512 created and destroyed native identities across the two
  ownership epochs. Evidence is in `lifecycle-smoke/`; its timings are not
  performance results.

**The final targeted harness is suitable for the stated new-source comparison.**
The declared native plan contains **135**, not 117, processes:
3 repeats × 3 engines × (6 native workloads × 2 passes + 3 lifecycle shapes).
There are 108 native processes and 27 lifecycle processes. The manifest and
actual row count govern completion. Numeric acceptance remains a separate
post-run step; no result was selected or discarded during this review.

## Source, build and runner controls

`run.py` binds root source files, root/harness Cargo manifests and locks, the
toolchain descriptor, harness/runner source and both fixed controls. It checks
those bytes after build and again before every child, and checks the actual
ELF digest before every child. Build uses exact `+1.100.0`, release, thin LTO,
one codegen unit and locked/offline dependencies. The recorded source-head SHA
does not replace the exact per-file map if preparation was still a dirty tree.

The same linked executable dispatches all three controls. Each observation is
a fresh process pinned to guest CPU 0. A deterministic shuffle changes the
serial order within each complete repeat. The shared timing file lock prevents
cooperating local runners from measuring together; it does not establish
physical host exclusivity or control unrelated host workloads.

Both stdout and stderr are retained for every completed child. The uncompressed
JSONL SHA-256 is preserved before lossless gzip; the output directory must be
new. An interrupted campaign remains incomplete until an explicit source-bound
resume preserves the completed observations. The independent replay validates argv,
manifest/task identity, child metadata, counts, all raw checksums and histogram
arithmetic before accepting the data.

## Native semantics and timed boundaries

All native controls use the same fixed `DefaultHasher` builder, 65,536 u64 keys,
256 shards, one calling worker, and the same xorshift traces. F7 and current
retain the exact native Key, Value, TTL, callback and transaction semantics.
This does not alter the production default randomized-hash trust model.

| Workload | One timed logical operation |
|---|---|
| read | Hash, shard admission, exact lookup, guarded scalar read and unlock |
| overwrite | Complete existing-key replacement and returned-old-value handling |
| tx2 | Two-key transaction, including both updates and synchronous retirement |
| tx-churn | One atomic two-key move: one real deletion and one insertion |
| sparse-expire | Set one past deadline, sweep all shards, remove exactly one record, and reinsert it |
| no-due-sweep | Visit the complete 256-shard sweep with no due record |

Each native pass first runs 1,000 warmup operations (or fewer in smoke). The
warmup is not a claim that every resident key has become cache-hot. Throughput
uses 2,000,000 operations for read/overwrite/tx2/tx-churn and 20,000 for the two
sweep paths. Latency uses 100,000 independent per-operation samples per process.

Trace construction, store setup, warmup, process-memory parsing, the reference
model and final validation are outside the main timer. The timed loop includes
the selected complete action, checksum accumulation and ordinary loop overhead.
Throughput and latency are separate processes. Latency includes Instant timing
overhead without subtraction; it is closed-loop service time, with no arrival
queue or fixed-rate SLO claim. The latency buffer is reserved before timing.

Process CPU covers execution of the measured process during the timed interval;
it is not fixed-target-throughput CPU utilization. No instruction, cache-miss,
coherence or physical traffic attribution follows from these fields.

## Exact histogram preservation

The new histogram is formed after timing by sorting every recorded u64 sample
and counting identical values. It does not replace individual samples by bucket
midpoints or rounded ranges. Counts sum to the exact sample count; nearest-rank
P50/P95/P99/P99.9 and maximum can therefore be reconstructed exactly from the
archive. P99.9 is emitted only at 100,000 or more samples. The Python replay
independently checks sorted unique values, positive integer counts, the total
and every reported quantile. Medians across three per-process quantiles must
remain labeled as medians of run quantiles, not a pooled service percentile.

## Native oracle and its limits

After timing, a separate Vec<Option<u64>> model replays both warm and measured
traces, including wrapping pair updates and ownership moves. The child compares
the measured checksum, reads every declared key and checks exact final values
and physical resident count. Sparse expiration also asserts exactly one
removal for every complete cycle; no-due sweep asserts zero removal.

The Python replay regenerates traces and the reference values independently,
checks reported checksums/counts and verifies matching examination totals
across the same-hash controls. Final values themselves are not exported in the
aggregate artifact, so their exact post-run check is established by the
inspected, successful child assertions, not by rereading those values from the
JSON. In particular, tx2's pair sum is invariant; checksum agreement alone would
not establish that each individual key was updated correctly. The complete
per-key child validation is essential and remains present.

## Coverage gap found and corrected before measurement

The inherited lifecycle path originally measured point insertion, growth,
removal and Drop, but never ran a native transaction. It could not evaluate the
new `mem::swap` retirement path for a large inline or heap-owning value.

The added `replace_all_pairs` stage keeps the existing three shapes and process
matrix. After initial growth to 2n live objects and complete payload validation,
it creates a new V for each existing key and replaces adjacent pairs through
the full transaction API. The phase timer includes all new construction, n
two-key transactions, publication and synchronous destruction of all 2n old
objects. Its row explicitly reports **n transactions / 2n objects**.

After the phase, every new identity and every payload byte is validated; native
creation is 4n and destruction is 2n. Owned removal and actual Drop of the final
2n objects are timed separately; final creation and destruction both equal 4n.
The same generic method is instantiated for every control. Non-Clone identity,
heap ownership, inline movement and destruction are real, although the atomic
lifetime counters and constructors are part of the measured lifecycle cost.

Lifecycle batches have no per-operation quantiles. The large-inline replacement
stage addresses a concrete cost risk in this change, but it does not cover large
declared N, arbitrary custom Drop behavior or contended multiwriter native
transactions. Those properties must not be inferred from a handful of batches.

## Memory and final acceptance boundaries

RSS/PSS are whole-process observations. Native snapshots include traces and,
in latency mode, the reserved sample buffer. Later snapshots also include
reference models, histograms/JSON values and allocator-retained pages. They are
not exact engine allocation totals; native allocated-object counting is a
separate census. Lifecycle snapshots include already retained stage records.
The full before/populated/after/drop sequence and any inconsistent VmHWM
observations are retained; no favorable endpoint is silently substituted.

This matrix checks the new source against both original Baseline and exact F7,
including ordinary paths that were previously adverse. It does not replace
the separate Kevy/Redis/Valkey interface comparisons, durable confirmation and
recovery checks, multicore contention tests, or the unresolved physical-host
measurement boundary. Reducing allocation calls is not sufficient to pass the
complete-path performance gate.

## Numeric replay status

`verify_native.py` completed its independent replay of `results/native` without
running any benchmark. Source/ELF/evidence checks, manifest coverage, independent
traces, histogram and arithmetic reconstruction, exact lifecycle counts, all
per-run ranges and paired-repeat ratios passed. The receipt is
`NATIVE_NUMERIC_REVIEW.json`; complete readable tables are `NATIVE_RESULTS.md`.

Accepted scope: 135 complete rows, 77,760,000 timed native operations, 54 exact
histograms / 5,400,000 latency samples, 442,368 created/destroyed native objects,
and 110,592 lifecycle replacement transactions. All 24 VmHWM inconsistencies
are retained. Original measured ELF
`3d71f4edf0541d5d1a3c071d55894af775bc6455fc7dac7852b77a46db267160`
was available and verified; the exact uncompressed raw stream hashes to
`353c1239d179a501091221161ca43568beeec5f2ded3545cb8e71790fa7f2053`.

Numeric acceptance does not imply default promotion. Candidate/F7 scalar tx2
CPU has a paired median ratio 0.9070 with all three repeats lower, while tx2
P99.9 has paired ratios 1.6721, 0.7167, and 14.4685. Read P99.9 is higher than
original Baseline in every repeat. For inline4096, replacement CPU versus F7
has paired median ratio 1.0680 with only one favorable repeat; the five-stage
lifecycle is slower than Baseline in all three repeats in both wall and CPU.
These unfavorable observations remain part of the adoption decision.

The later Issue #51 unlocked-load disclosure is recorded in
`Q8_CHECKPOINT_UPDATE.md`. Native rows lack absolute per-child timestamps;
available archive mtimes precede the disclosed 16:52–16:54 UTC load but do not
exclude earlier unlocked compilation/preflight or other shared-host activity.
No observation is removed or relabelled as isolated on that basis.

### Recorded ENOSPC interruption and resume

The first runner retained 46 complete observations; writing observation 47
was truncated when the workspace volume became full. `resume.py` preserves the
entire interrupted raw stream separately, requires exactly that 46-row prefix,
and checks the original source map and ELF before resuming the existing plan
at observation 47. It does not rerun the 46 valid observations or select by
runtime. Remaining streaming output uses `/tmp` before final compression.

The replay additionally verifies the interruption archive's original SHA-256,
the complete retained prefix byte for byte, the single incomplete observation,
zero valid-row replay and the separately recorded resume-controller hash.
The final intended scope is **135 complete observations plus one preserved
truncated observation**, not an error-free campaign. `all_children_successful`
describes the final complete rows; it must not be interpreted as zero
environmental failures. The interruption remains part of the hardware/runtime
context and is not grounds to discard unfavorable complete measurements.
