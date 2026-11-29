# Resume: #42 C1–C3 complete; do not replay completed matrices

Highest objective: minimum necessary cost and best actual performance.
Originality is optional. Keep the smallest correct established implementation
when stronger; do not add structure for continuity or theoretical unity.

Branch: `research/issue42-paid-location`. Draft PR #43, based on the preserved
#37 research branch. Main remains `306d40af3cbf2fa591ddc7735064078ce2000903`.
No merge was made. No hardware experiment remains running or queued.

## Start here

1. Read [REPORT.zh_CN.md](REPORT.zh_CN.md), [DECISIONS.md](DECISIONS.md), and
   [audit/PQI_REFRESH.md](audit/PQI_REFRESH.md). The latter preserves both the
   initial frozen inputs and later published P/Q updates, with exact blob refs.
2. All declared #42 measurements are complete: **12 matrices / 1,687 rows**.
   Their completion receipts and all individual aggregate observations are in
   `hardware/results/`. #37's old 1,347 rows remain unchanged; never replay them
   or C1/C2/C3 merely to select better runs.
3. Independent source/proof/numerical reviews and full three-run ranges are in
   `audit/`. Source-review authorship, engine/harness authorship and numerical
   review roles are explicitly separated. CI passes at the post-measurement
   formatting commit; see `audit/CI_GATE.json`.

## Frozen source and actual artifacts

| Stage | Frozen source / status | Observations |
| --- | --- | ---: |
| #37 inherited | 1913b57fa0e561acf9b83e95c1f75e26e9434886 | 1,347 historical, not replayed |
| C1 direct reads / equal hints | 4a1eaea9987341888b497be5aafbee671c5c1381 | 210 throughput + 75 tails |
| C2 native | a3afa0c9bb227fd829f8ea0b6c16d76f01847163 | 294 throughput + 147 tails |
| C2 byte path | same measured source map as a3afa0c | 288 throughput + 288 tails |
| C2 native lifetime | 572289e8c6df01c376f8f953f8bb6a5403bb7272 | 75 plain + 25 counted |
| C3 native shards | 572289e; unchanged C2 native source/ELF | 126 throughput + 63 tails |
| C3 byte default256 | 572289e plan; unchanged C2 byte source/ELF | 48 throughput + 48 tails |

The individual manifest is authoritative for its recorded Git HEAD, complete
source map, argv, order, build and actual ELF. C2 byte's second phase was launched
after an evidence-only commit; this does not make its measured source different.

- C2/C3 native ELF: `be914efa3aec810ff274908a0534b8a6360e209082222fa1c57e0d9527f67857`.
- C2/C3 external ELF: `34da3b93748e4e245a610287ed2c660de4e537880b6bcf6be17e2f2f2d333d9b`.
- Census plain ELF: `ae29fc1d2872dcbc61dd50f67c746df353d3fdda608bf0122c24de844743d2ea`.
- Census counted ELF: `fca916ceebf0be3122d854cfe5411f91734480201d26983fc3479e0cfcd15355`.

C1 evidence was published at `234d413bf238be8790d46ac9c0f242924ab0585a`;
C2 native evidence at `5cca9ea0ed6de17f864234d677df1f22a19a9ef2`.
Post-measurement CI/formatting commit is
`578108ef5a2008dea6d6f98b6b4678d80290cb2b`. It only adds the CI workflow and
wraps two old crate reexport lines. It changes historical source bytes, not the
algorithm, and is not relabeled as the source used for old measurements.

Strict numerical checkers deliberately compare current sources to their frozen
manifest. Rechecking historical data requires the matching source checkout and
actual archived/rebuilt artifact; do not weaken a failed hash gate or overwrite
completed outputs. The prior successful audits were performed before formatting.
Raw per-operation latency vectors were not retained; exact quantiles cannot be
reconstructed from the aggregate rows, unlike the independently replayed traces
and complete expected state.

## Current decision

No candidate demonstrates a universal full-path replacement win. Ordinary
Baseline remains the starting point. Narrow prepared hints and compact sparse
expiry remain conditional local results; large inline payloads retain a strong
Box control. Baseline's existing default256 was explicitly tested, not silently
replaced by the C2 matched16 guard setting. C2/C3 comparisons are later-batch
same-ELF evidence, not contemporaneous complete randomized comparisons.

The next *new*, separately declared experiment may test the one-expression
regroup reservation change discussed in `audit/NEXT_CAPACITY_NOTE.md`. It is
unimplemented/unmeasured; it may save reservation and add native leaf movement.
Do not call that an improvement until the whole lifetime is charged. P's latest
inline admission is another conditional input with mixed-read regressions and
fixed-participant costs, not a mandatory integration target. The source-envelope
alternative remains optional unimplemented theory.

Before new work, refresh remote P/Q/I comments and fixed source/review artifacts;
Issue tops can lag comments. Do not modify another researcher's branch. Freeze
a distinct source/ELF and a finite discriminator, preserve all regressions, then
seek external independent review of the concrete draft. Do not merge main.

Toolchain: `/home/agent/.cargo/bin/cargo +1.100.0` (Edition 2024).
Dependency cache in this workspace:
`/workspace/scratch/f24e11454917/toolchain/cargo`.
#35 physical-host/PMU admission is still blocked; guest wall/CPU/allocation
observations are real but exploratory, with no invented hardware counters.
