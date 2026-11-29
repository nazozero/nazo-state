# Independent final report review

**Verdict: PASS for factual, numerical, contract and interpretation consistency
within the report's stated exploratory scope.** No remaining report blocker was
found. This does not approve production replacement or a merge into main.

Reviewed report: `REPORT.zh_CN.md`, SHA-256
`435b0c6b372491e2840002f9a8c0dcf1f0d18685072884a73ec289fc66914382`.
The reviewer is the contract/review agent, separate from the root report author,
benchmark author and inline implementation author. Numerical evidence was read
from exact retained process stdout, not copied from the author's audit. The
machine-readable final check is `final_report_audit.json`.

## 1. Every displayed performance table was recalculated

| Chinese report table | Rows | Numeric entries | Absent-role markers |
| --- | ---: | ---: | ---: |
| First campaign's selected throughput witnesses | 4 | 12 | 4 |
| Complete six-condition Inline throughput result | 6 | 24 | 12 |
| Selected Inline latency/sample comparisons | 5 | 40 | 0 |
| Total | 15 | 76 | 16 |

All entries match independently computed medians/counts with the documented
formatting. Twenty-two additional narrative numeric groups were checked against
raw data: throughput ranges, process CPU medians, completed-writer lifecycle
rates, per-write CPU costs, the hot-write CPU regression percentage, sparse
tail sample counts, both campaign durations and the retained service/Drop
outliers. The full underlying English reports were previously reviewed as
recorded in `MEASUREMENT_REVIEW.md` and `INLINE_MEASUREMENT_REVIEW.md`.

The report now uses the exact inclusive summary-cell accounting:

* R3: 22,428 numerical cells + 3,780 empty cells + 336 repeat-count cells =
  26,544 checked cells.
* R4: 7,164 numerical cells + 1,260 empty cells + 108 repeat-count cells =
  8,532 checked cells.

The earlier R3 report display check comprises 298 numbers plus 28 absent-role
markers, not 326 numerical values. Existing frozen audit JSON field names are
left unchanged; the prose explains precisely what those counts include.

## 2. CPU and joint-load conclusions are supported

The single-role CPU/write comparisons were calculated as
`child_cpu_seconds * 1e9 / child_completed_writes` for each process, then taking
the three-process median. They are not ratios of separately summarized medians.
This yields Inline/Baseline 44.369/48.917 ns for disjoint writes and
558.285/444.953 ns for hot writes. The report's approximately 25.5% higher
hot-write CPU cost is consistent with those per-process measurements.

Pure-read and disjoint-write positive results remain visible. Their observed
ranges are separated in the retained repetitions, while hot-write throughput
ranges overlap. The ordinary mixed result correctly reports opposite changes:
Inline reader range 2.666–2.693 M/s is below Baseline 8.514–9.743, while Inline
writer range 41.805–42.991 exceeds Baseline 34.885–36.536. It is not described
as a Pareto improvement or a workload-neutral sum of operations.

Hot paired transactions are correctly treated as exclusive transaction paths.
Their readers do not exercise exact projection or shared point-read admission.
Both the higher total process CPU than Baseline and the reader regression
against node-based Scoped remain disclosed. The report does not conclude that
removing Node allocation makes every path faster, or isolate every timing
difference as the effect of that one allocation.

R3 and R4 use different frozen binaries and run sets. The report uses the R4
Baseline as the denominator for R4 conclusions and does not use reduced R4
outliers to erase R3's larger observed pauses. Percentiles come from separate
latency passes, and sparse Baseline hot-pair reader samples remain identified.
No confidence interval, fairness bound, population P99.9 guarantee, PMU-derived
causality or open-loop SLO is asserted.

## 3. Semantic and scope corrections were checked

The report accurately distinguishes the ordinary Baseline from C4's stronger
full-snapshot/expected-View contract. It states that Baseline already lacks a
global Root CAS and per-point full-map rebuild, so the research is not credited
with removing a cost the production control never paid. Once-only callbacks,
complete declared transaction dependencies, protected TTL observations and
synchronous native owning returns remain required.

The final wording makes three material distinctions explicit:

1. The core change is concentrated in local admission, while the research
   interface still uses fixed participants and is not a drop-in production API.
2. Zero-Copy here means direct borrowing, no required Clone/serialization, and
   no copying of the Vec/String owned payload buffers during ownership
   transfer. Rust move, `mem::replace` and table growth may move V's inline
   bytes; arbitrary native values are not claimed to undergo zero byte moves.
3. Summary-cell counts include empty values and repeat counters, as detailed
   above.

The source review's important limits survive into the final report: O(P)
writer scans, O(SP) reader-slot space, whole-callback blocking in Inline,
same-shard false conflicts, no fairness/nonblocking bound, and omitted prepared
reads/dynamic registration/durability. Projected's paused-reader same-shard
progress witness is not assigned to Inline. F expiry filtering and Q address
or route evidence are not promoted into native ownership or interpretation
consistency by themselves.

The installer-closing argument is described as a conditional lifecycle rule,
including untouched targets, non-restoration of expected identities and an ABA
reuse restriction. It is not called a native MCAS implementation, complete
snapshot algorithm or progress proof. Known distributed reader indicators and
close/drain techniques are acknowledged; no worldwide novelty or universal
minimum-instruction theorem is inferred.

## 4. Validation sizes and provenance match

The reported model counts were independently summed from their retained JSON
receipts and their source hashes were checked:

| Model | States | Transitions |
| --- | ---: | ---: |
| Six positive projected-permission cases | 26,291 | 71,536 |
| Protected-time TTL | 28 | 33 |
| Conditional installer closure | 1,653 | 6,330 |

The expected negative witnesses are retained. These are finite SC checks,
with separate mixed-order reasoning, rather than exhaustive Rust weak-memory
or allocator-provenance verification.

The Inline verification receipt binds the reviewed library, tests and Cargo
files. Its ten native cases plus one compile-fail doctest in debug/release,
513 per-object native deaths, 8,000 collision-differential operations, 8,000
conflicting once-only updates, and 4,000 writer plus 4,000 reader transactions
match the inspected test source and receipt. The report explicitly attributes
execution to the implementation author and static review to the independent
reviewer. It does not recast those roles as external certification.

The old prototype's final polling-only delta has a nine-test debug rerun; its
earlier release test result is not presented as a final-source release rerun.
The 4,096-step paused-reader exact-retention test remains a separate native
witness and is not confused with a sampled performance result.

## 5. Checkpoints, main and stopping decision

The raw and summary blobs were checked directly in both stated data commits:

* R3: `987f4b4e1b7fcd80739bcd702642e61c311b71d0`.
* R4: `98466791c8bf957151604f7786b564a4ac48e89e`.

Their digests match the respective completed receipts. Both source commits
and all measured-source manifest checks are separately bound by the two
independent measurement audits. A fresh `git ls-remote --heads origin main`
returned `306d40af3cbf2fa591ddc7735064078ce2000903`. The production `src`, root
Cargo files and `docs` have no diff from that Baseline. All committed changes
from parent `94f52885509d9a7ae08798ee3c8f7d790ca2bac7` through the reviewed data
checkpoint are within `research/local-frontier/`.

The resulting decision is proportionate to the evidence: keep Baseline as the
general default; preserve Inline's concrete local opportunities and the
Projected progress/ownership witness; retain negative cases and stop adding
variants without a new application-supported benefit hypothesis. The 444
completed processes belong to two exploratory campaigns, not a new admission
of the unchanged formal hardware gate. No new experiment, selective rerun,
production change or main merge is requested by this review.

This sign-off binds the report hash above. A later substantive change to that
report or its numerical inputs needs a corresponding review update.
