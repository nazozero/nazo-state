# Summary generation review

Reviewer: `tail_source_audit`. This is a lightweight schema/provenance audit,
not a performance campaign or a numerical conclusion about engine superiority.
No compiler, benchmark or profiler was run during the shared campaign.

## Exact measured-source mapping

The local timing commit and published commit were independently resolved with
`git rev-parse <commit>^{tree}`. Both returned the same tree:

| Identity | Exact value |
|---|---|
| Local timing commit | `45b2c4756963a4755ad6b1181cde8217d8f4c404` |
| Published commit | `e412862b47c5d2a94f94ee47336554539538b55b` |
| Shared tree | `af661b511d4c7a2d7cc43f1cda6ce144cb0e70c5` |
| Runner SHA-256 | `4d94f463c2efc8e4608a54d36fc19e3623484dedab960b5ecf4f61c32f3cac21` |
| Harness SHA-256 | `de4c05062fd252d0f06613a975704fb87d64eca23168b7ef26e79d5c5ca683b6` |

The runner and harness hashes were recomputed from the actual bytes returned by
`git show e412862b...:<path>`, not inferred from commit-message text.
`summarize.py` accepts these two heads with the original runner only for the
retained first five formal records. The explicitly named resumed pair below
applies to later records. It preserves each receipt's original head in
`source_commit_raw`, checks the head/runner pairing in every receipt, and checks
the harness digest in both build input manifests. On execution it rechecks
both published trees and their committed source bytes. A portable clone may
lack a local unpublished object; that absence is reported, while both published
objects and their exact source bytes remain mandatory.

The source-header correction is an identity mapping between equal trees, not a
replacement of recorded source identities or permission to accept later heads.

## Lock-acquisition correction and retained evidence

The controller was stopped while waiting for the sixth run, without an active
owned benchmark. The five complete formal records were retained byte-for-byte.
The new controller changes lock admission from 0.5-second nonblocking polling
to blocking `flock`; it still holds the same shared lock over setup, timing and
teardown. This has a separate explicit source identity:

| Identity | Exact value |
|---|---|
| Resumed published source | `224a684d4eb7e19c7e1a13038c6eb4f74d943d16` |
| Local same-tree commit | `11aa9a4be395c1e39dc7210be0ea60359baedc65` |
| Resumed tree | `edd9370254218942229c8f33c2b8b9eba677c19f` |
| Resumed runner SHA-256 | `60b2e650d20a5c3747ec388e3da6d7e94b42a9c07b4234d01ca9401de8126bb8` |
| Retained five-record prefix SHA-256 | `16831b1ebd07a2866d9bda31241aacc426b99acac1ffb6d79ee6cf870d26ed05` |

Independent Git reads confirm both resumed commits have the stated tree. The
old-to-new commit diff contains exactly the runner, the experiment document and
the correction receipt. Within the runner the only changes are lock admission,
the pre-run waiting message/space-wait loop and the receipt's
`acquisition: blocking` label. `execute`, command construction, benchmark CLI,
measurement code and child-process policies are unchanged. Every compiled
input path from both build manifests has an empty diff across these commits.
The resumed committed harness still hashes to `de4c0506...683b6`.

The validator accepts only the three explicit head/runner pairs:
`45b2c475...` or `e412862b...` with the original `4d94f463...` runner for the
five retained IDs, and published `224a684d...` with `60b2e650...` thereafter.
The resumed local `11aa9a4b...` is checked as a tree witness, not admitted as an
unobserved receipt identity. It rejects a new head combined with the old runner
and any other unselected head. Resumed records also require the blocking label.
The correction file must match its published bytes, and the first five complete
JSONL lines must match the retained-prefix digest above. No existing records
are rewritten or replayed by this mapping.

The retained five records passed the new validator in memory. Synthetic mapping
controls accepted the exact resumed pair and rejected the mismatched runner
and unselected local head. These controls generated no summary outputs and did
not run workloads. This retained five-record prefix is distinct from the six
earlier **uncoordinated** records, which remain excluded.

## Initial partial verification (historical)

Five complete checkpoint receipts were available at this audit. They were read
in memory and passed the corrected validator with zero reported problems.
No `summary.json` or `summary.csv` was written. The campaign was still active,
so no three-repeat or complete-inventory acceptance is claimed here.

The first draft expected a background event exactly at the end boundary. The
frozen harness actually iterates through `(total_ms - 1) / period_ms`, excluding
that event. The validator and explanatory rule were corrected to the source:
for a 1,000 ms warmup plus 6,000 ms measurement at 100 ms intervals there are
69 total events, of which scheduled offsets 0 through 5,900 ms belong to the
measurement cohort. The original two event-count discrepancies were in the
summary code, not missing campaign data. All five receipts then passed.

Small in-memory controls additionally checked that:

- Substituting the explicitly verified published head for the same-tree local
  head is accepted; substituting an unrelated head is rejected.
- Qualified P99.9 remains `None` for an absent operation class or fewer than
  100,000 observations. An all-null three-run group has `n=0`, `missing=3` and
  null median/min/max, never zero.
- Pair ratios are computed before aggregation. For parent `[1,10,100]` and
  candidate `[2,100,101]`, ratios are `[2,10,1.01]` and their median is 2;
  the ratio of run medians would be 10 and is not the implemented operation.

These synthetic values are arithmetic test controls, not measurements.

## Full execution checks and retained boundaries

Only the named formal files `checkpoint.jsonl`, `comparators.jsonl` and
`durability.jsonl` are supported by the CLI. The six uncoordinated prefix
records and eight smoke records are excluded. Each formal receipt must contain
the shared `/tmp/nazo-state-round5-timing.lock` acquisition covering the whole
run. Plan bytes, receipt plan rows, source identities, parent/candidate ELF
digests, server digest continuity and I/O thread configuration are checked.

Expected arrivals are independently recomputed with integer arithmetic,
including the warmup ceiling and end-of-run floor. Window inventory, durations,
offered/read/write/completed/error/late counts and histogram sample counts are
checked against those boundaries. Background event counts, schedule offsets
and elapsed durations are also checked. This does not reconstruct HDR samples
from unretained individual timestamps; quantiles remain those of each recorded
histogram.

All receipt rows, failures, duplicates, parse errors and planned-but-missing
runs remain visible. Invalid rows are excluded from aggregation without being
deleted. Each condition retains all workload parameters, durability, variant
and I/O thread count. In particular I/O-thread 1 and I/O-thread 4 are distinct
groups. Repeats must be exactly 0, 1 and 2. Each field records its eligible
count and `complete_three`; partial medians are descriptive and cannot be
presented as a complete three-repeat result.

P95/P99 and both qualified/observed P99.9 are preserved separately for overall,
read and write arrival/queue/service latency. CPU scopes remain distinct: raw
process/total samples, qualification-gated total CPU, and cohort native/client
accounting. The per-run CSV also keeps sample brackets, warmup debt, context
switches, faults, memory, checkpoint elapsed times, actual server config and
source digests. No per-run percentiles are averaged or pooled.

The complete 30-run checkpoint campaign has now passed the requested temporary
summary generation and independent arithmetic audit: 30 successful/eligible
records, zero issues, 6,120,000 measured requests and 342 scheduled windows.
All 24 actual compiler-input entries (12 per variant) match their specified Git
bytes: candidate inputs against published `224a684d...`, parent production and
top-level Cargo inputs against F7 `ac8f724...`, and parent shared harness inputs
against `224a684d...`. The independent check also verified 3,096 nonempty saved
histogram summaries' ordering/gates, 1,338 aggregate spreads, 285 within-repeat
ratios and 95 ratio spreads. This audits saved summary fields, not reconstruction
from absent operation samples/HDR buckets. See [CHECKPOINT_DATA_REVIEW.md](CHECKPOINT_DATA_REVIEW.md)
for exact digests, counts, results and adverse observations.

The per-run summary now also derives worker/background cohort CPU per completed
request and process/worker/background context switches per completed request.
Original totals and their distinct scopes are preserved. All 30 checkpoint
process CPU qualifications are false; no raw process value is promoted into
the qualification-gated field. The no-checkpoint candidate repeat with
12.641632255 s P99.9 remains eligible and present.

Only the checkpoint campaign was summarized into the separately requested
temporary directory. Formal final output files were not overwritten while
comparator/durability measurements continued. The final evidence review now covers 86 complete records and seven explicitly
missing durability records after control-session loss. All observed records
passed the independent source/count/arithmetic checks, but the planned campaign
is incomplete and the full summary correctly exits 1 with seven missing-receipt
issues. CPU qualification is false for 85 records and true only for
`sync-nazo-durable-r0`. The three published gzip ledgers were checked losslessly,
and gzip-only reproduction matched the plain derived outputs exactly. See
[FINAL_DATA_REVIEW.md](FINAL_DATA_REVIEW.md) and
[final-independent-audit.json](final-independent-audit.json). No additional
measurements or profiling were run to fill the missing evidence.

## Lossless archive support

The summarizer prefers each active plain `.jsonl` ledger when present. If it is
absent, it reads the corresponding `.jsonl.gz` directly using Python's standard
library. `summary.json` records both the stored artifact SHA-256 and the exact
decompressed byte-stream SHA-256, plus their byte lengths and compression mode.
The preserved first-five-record check is applied to decompressed original
bytes, before text/JSON parsing; compression cannot change that proof boundary.
The existing `inputs_sha256` map names the actual stored file, including its
`.gz` suffix when applicable.

A temporary two-line fixture, compressed with `mtime=0`, verified lossless
fallback, both hashes, preserved line-prefix bytes, preference for a simultaneous
plain file, and missing-file behavior. The fixture was removed automatically.
No formal receipts were compressed, no formal aggregate was generated by this
archive fixture, and no active campaign data was changed for that check. Deterministic archive creation
remains a final-delivery step owned by the root.
