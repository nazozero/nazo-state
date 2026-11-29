# Independent final report and handoff review

## Acceptance

**Accepted for publication as a completed, scoped Q7 research package. No
unresolved numerical, source-binding or conclusion blocker remains in the
report and handoff bytes identified below.** This acceptance does not approve
the six-predicate candidate as a production default, establish an engine win,
or close the hardware/durability gates.

Reviewer: `audit_round6`, independent of the report author, timing harness
author, controls author and census implementation author. This reviewer
previously inspected the source and allocator boundary and independently
implemented and executed the C1 artifact/trace/numerical auditor. The C2
machine-readable acceptance was produced by root, separately from the census
author; this final review also directly checked the cited census observations.
No new compilation, benchmark or measurement was performed during final review.

Reviewed deliverables: [report](../REPORT.zh_CN.md),
[handoff to F](../HANDOFF_TO_F.md), [recovery instructions](../RESUME.md) and
[source mapping](../SOURCE_MAPPING.json). Earlier methodology findings and
their resolutions remain in [HARNESS_REVIEW.md](HARNESS_REVIEW.md) and
[PRIOR_AND_COST_AUDIT.md](PRIOR_AND_COST_AUDIT.md).

## Numerical verification and interpretation

The final whitespace-compacted C1 summary contains the same accepted data.
The independent C1 auditor verifies all 403 processes, 806 stdout/stderr
members, 6,316 rows, 1,264 summary cells and 32,505,856 histogram samples,
including source, checksums, native record geometry, operation counts and
exact nearest-rank quantiles. Its final receipt binds the compacted summary.
The C2 receipt binds 31 processes, 62 original streams and 311 observations.

For the final report, all **784 metric cells across 205 entries** in
`PAIRED_ENGINE.json` were independently recomputed from the summary. Baseline
and candidate round arrays, individual ratios, median paired ratio, ratio of
separate medians, win count, round count and extrema agree exactly. The
report's printed rounding agrees with these values. These are descriptive
paired observations, not significance tests or physical-isolation evidence.

Selected complete-Store CPU figures independently rechecked:

| Fold case | Baseline ns/op | Filter ns/op | Median matched filter/baseline ratio | Filter wins |
|---|---:|---:|---:|---:|
| u64 mixed50, n=65,536 | 45.903 | 49.491 | 1.0997 | 2/6 |
| bytes256 miss, n=65,536 | 166.153 | 150.134 | 0.9323 | 6/6 |
| bytes1024 miss, n=65,536 | 388.579 | 350.972 | 0.9150 | 6/6 |
| bytes256 tx2, n=65,536 | 277.369 | 310.294 | 1.1357 | 1/6 |
| bytes256 tx2, n=111,411 | 317.062 | 475.726 | 1.2912 | 1/6 |

The report separates process CPU from wall time. For the two long-key miss
cases, wall matched-ratio medians are respectively 0.9323 and 0.9151; the
second differs from the CPU value at the displayed precision. The report and
handoff use the correct metric. In the Sip/bytes64 mixed50 example, the
separate wall medians imply about 30.7% improvement, but the candidate wins
only 1/6 matched rounds and the paired-ratio median is 1.0278. The stated
warning against interpreting the ratio of medians as consistent improvement
is warranted.

For u64 mixed50 tail sampling, the baseline P95/P99/P99.9 medians are
170.5/205.0/292.0 ns; filter gives 172.0/208.5/307.5 ns. The P99.9 arrays are
286/291/293/313 and 307/308/298/374 ns. Each paired candidate result is worse;
the paired-ratio median is approximately 1.0659. Each printed table cell is
the median of four per-run quantiles, not a pooled service quantile. Timer
overhead remains included; no percentile subtraction or service-tail claim
is made. All retained extreme values remain available in the evidence.

The five natural-build cache comparisons, direct/cached short-key values,
full-capacity replacement/churn values, large-value churn/reserve values and
PSS examples also agree with the corresponding summary rows. Natural-build
ratios are paired filtered/recompute observations; their two displayed
separate medians must not be divided to reproduce that column.

## Cache, ownership and memory claims

The report correctly preserves the distinct questions answered by the
controls. `filtered/recompute` holds layout and full-hash filtering constant
and changes the resident rehash callback. `cached/filtered` isolates the
full-hash prefilter on the existing record. Direct/lean/cached remain net
representation controls and cannot identify an isolated eight-byte
instruction cost. No universal key-length break-even threshold is asserted.

The cited independent lifecycle gives 45,056 versus 71,164 key-hash calls,
removing 26,108 resident rehashes. Saved Hasher-interface input is 1,879,776 B
for bytes64 and 6,892,512 B for bytes256. The byte counts include the key's
hash protocol, not merely key length, and are not physical bus traffic.
Fresh hit and miss queries still each hash 4,096 query keys. Hash-prefilter
Eq counts and the complete-collision counts match observations; exact Eq
remains necessary. Correct use still depends on equal keys hashing equally,
compatible borrowed identity and an unchanged hash seed.

The eight-byte record difference at 131,072 physical buckets is 1 MiB,
including empty buckets: 16 B/live at 50% occupancy and approximately
9.41 B/live at 85%. The result cannot be converted into a fixed cache-miss
count. The new dependency/cache-line discussion correctly distinguishes
query hashing, control scanning, record reads, Vec-backed key dependencies,
Box payload dependencies and CPU overlap. Its statement that a 16-byte
control load may cross a 64-byte line is compatible with the unaligned
probe path; neither width implies a measured miss or traffic count. The ELF
claim is now explicitly scoped to the inspected Fold / Bytes<256,true> /
Owned specialization.

The large-value census snapshots are correctly identified:

| Direct u64, 256-byte value | Inline | Box |
|---|---:|---:|
| Requested live bytes at 16,384 live values | 8,683,536 | 4,751,376 |
| Full-lifecycle requested peak bytes | 13,025,312 | 4,751,376 |
| Allocations through that growth snapshot | 14 | 16,398 |
| Allocations through the entire lifecycle, including final shrink | 15 | 16,399 |
| Requested live bytes after deletion to 512 values | 8,683,536 | 688,144 |

The timing Box directory figures are now explicitly initial / after churn /
after forced reserve: 3.125 / 6.250 / 12.500 MiB. They exclude separately
allocated payload. Census is a separately ordered counter fixture, not the
timing trace; its allocation peaks cannot be attributed to the timed trace
or to process RSS/PSS. All 31 final counter lifecycles balance 362,656 value
creations/destructions and 322,259 allocations/deallocations, with no realloc.
Requested-live zero is an allocator-boundary balance, not proof that process
RSS becomes zero or that the allocator returns every page to the OS.

Inline native ownership, borrowed reads and movement of owner headers do not
require stable addresses for ordinary non-Clone values. Large inline values
can still make movement expensive. The report and handoff charge Box's extra
allocations and payload while allowing it as a scoped representation choice.
They neither impose boxing on all values nor infer that all values must be
inline.

The existing PreparedRead lifetime/seed/store binding is preserved. It caches
query hash/shard, not bucket location or value. The “four passes” example is
now expressly n=65,536 with 262,144 reads in batch mode; it does not describe
all dense or tail jobs. The fixed phase-order/cache-state confounding is
acknowledged, so no causal prepared/ordinary speedup factor is accepted.

## Source and claim boundaries

The original measured source is
`d8d6a885664d5447c167e8bba61d02aa0d710bfa`; the public source is
`1d5ba7a773ef1c4c690d31e2d2380175165bccb1`. I read both Git commit objects:
they share tree `6aeb2e3571dfea22f5c47644bb9f7c50caebcc9b` and parent
`dcd79a70eea2dbd3939fddb242e87d7d79342efc`. Differences are the author and
committer metadata and a final newline in the commit message. After removing
those differences, the payloads agree. Independently hashing the preserved
original commit payload with Git's object framing reproduces the original
measured SHA. The report, mapping and recovery instructions now describe the
newline difference accurately and retain the historical measurement source.

The recorded F inheritance remains
`564a15be867ba8c7c8d2f621bf1d637641317dce`. Acceptance is scoped to the restored
checkpoint and the Q7 artifacts; it does not silently substitute the later
report commit as measured implementation.

The hardware description is a shared guest reporting Xeon Platinum 8573C and
64-byte cache lines, with logical CPU affinity. The report expressly leaves
physical exclusivity, PMU evidence and multicore contention unestablished.
The process-CPU metric is not fixed-throughput multicore utilization. Native
single-thread closed-loop API tails are not queued or durable service tails.
Root durability source is unchanged, but the experiment does not instantiate
the durable commit path; unchanged source does not constitute durability
acceptance. No claim of superiority over Kevy Embedded, Redis or Valkey is
accepted or present in the final deliverables.

The decision to retain existing Baseline storage, resident hash and absent-
only insertion while withholding the six-predicate default is supported by
the mixed complete-path results. F's next investigation is limited to actual
remaining capacity, movement/retention and sparse-TTL cost gaps, with full
lifecycle and semantic costs. No new structure, strategy layer or originality
requirement is introduced by the handoff.

## Findings closed before acceptance

The author corrected five scope/precision findings; none required changing
raw data or rerunning measurement:

1. Scoped the inspected merged ELF/query behavior to the actual specialization.
2. Distinguished complete-lifecycle allocations from the growth snapshot.
3. Labeled the Box table directory at each relevant capacity stage.
4. Restricted the four-pass PreparedRead example to its actual job geometry.
5. Included the commit-message trailing-newline difference in source transport.

The portable C2 auditor now accepts an optional original `--binary` path and
requires `--output`. Its retained acceptance receipt records
`binary_verified: true`; portability without that argument does not pretend
to verify unavailable ELF bytes. This audit-tool change does not alter the
measured source, trace, data values or mechanism counts.

## Final byte bindings

These hashes bind the reviewed final artifact bytes. Later content changes
require an updated review; the acceptance does not bind a guessed future
commit. `FINAL_INTEGRITY.json` is assembled separately after reviews finish.

| Artifact, relative to the Q7 directory | SHA-256 |
|---|---|
| `REPORT.zh_CN.md` | `f0fd3c5d32b544dcf1ec9c680e67e9406d19864c8cbfb1bd05108f2df05c4505` |
| `HANDOFF_TO_F.md` | `5f58a126eacd2f88f84482e846f04d6766c7ddccf00df63683f9f449f354d62d` |
| `RESUME.md` | `3ee38ab66f95b272d7350f367b6e5661a6730cd92f5178ba3a6ef660c27703a1` |
| `SOURCE_MAPPING.json` | `31d7c30874495dea55c71c1ba0496b3f2b0ac39c97bc465cc50c185212d40015` |
| `results/c1-storage-and-engine/summary.json` | `b6b59cb22b270ae3070caa6ea62cbb9937756639a057c2ed05063aaf766b8da7` |
| `results/c2-logical-and-allocation/observations.json` | `c6a39d647caabc3d2eeb346f97fa421dd74eb4fcb652576a552afee22e8a9e33` |
| `review/PAIRED_ENGINE.json` | `e9ebaacd0f5c20e517cac11a3cbc41aa3cba13e36052f94cbd93964630411566` |
| `review/C1_INDEPENDENT_AUDIT.json` | `d630a377646b1a76116dd4dfc16c513f01b2f0a41c7c8f6e7e50ef82f458a413` |
| `review/C2_ROOT_AUDIT.json` | `80a22719d7f5cd8d4e98d33ea29294a4b6876ca643ccfe332135bea3c50dbb06` |

Final disposition: **accepted with the stated experimental scope; no new
default engine change or competition/durability claim is authorized by these
results.**
