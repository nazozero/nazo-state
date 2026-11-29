# Recovery checkpoint R3: all planned measurements complete; minimum-cost decision

Branch: `research/34-observation-round6`. Tracking issue: #34.
Main is not merged. No benchmark, build or test is left running.
Read `REPORT.zh_CN.md`, then `BASELINE_AUDIT.md` and
`theory/SEMANTICS_AND_COST.md` before considering another construction.

## Exact chain

| Checkpoint | Commit | Meaning |
|---|---|---|
| Parent Q5 R4 | b2d44bb17dd83dab6396c24504306b1cb71eec11 | Inherited complete evidence |
| R0 | aa5a15cff50721c072dae3f727d5c1be58e82062 | Recovery and initial hypothesis |
| R1 | 81c3335db42287880aedf10ca2daa792a4142ed7 | Full native prototype and direct controls |
| R1a / C1 source | fb36243217146078742078e290151b63f491d231 | Host metadata fix; C1 frozen source |
| R2 / C2 source | 2343feb8c162c3caa46c47810893d5f25686095a | C1 evidence, decision, focused key-cost plan |
| R3 | The commit containing this file | Complete C2 evidence, report, final audit |

The C1/C2 Rust source and actual benchmark ELF are identical. Full ELF SHA:
`fb03adf898ef150eb24eaf95da351d6ba9ce0728183f7f1e92e30d58aadbc879`.
Later reports do not substitute a new source for the measured one.

## Governing objective and completed decisions

The user explicitly prioritized lowest necessary computation and best actual
performance over novelty. Ordinary non-Clone native values need no permanent
address promise. Keep mature inline storage as the default starting point.

Stop developing the colored route or old pointer permutation for the ordinary
contract. The real pre-reserved split saving is shared by explicit bits and is
not a complete-path win. Natural grow uses only 180 projected routes out of
393,204; forced collision shows 16x raw slab retention. Preserve the scoped
result/counterexamples, but do not turn them into production requirements.

Do not globally remove cached hash. C2 bytes64 demonstrates growth/rebuild
tradeoffs that reverse the u64 preference. Keep actual Baseline lock, TTL,
transaction, ownership and persistence contracts. Existing inline records,
conditional clock checks and PreparedRead already implement useful minimal
paths. See the source audit for narrowly scoped future questions, not a mandate
for another data structure or a global rewrite.

## Completed evidence

- C1: 300 processes / 5,580 rows / 558 summary cells; 10 balanced rounds.
- C2: 18 processes / 306 rows / 102 summary cells; 3 balanced rounds.
- Separate census: 32 snapshots; routing-delta and 240 timing-footprint checks.
- 14 tests, strict all-target Clippy/fmt; native ownership, full collisions,
  arbitrary keys, churn/capacity, over-alignment and panic cleanup checked.
- Scoped mathematical/F-P transport proofs and finite models have independent
  cross-review and receipts. No concurrent native implementation is claimed.
- Actual C1 binary checked: address/explicit native-load bypass; true uniform
  free-list; old-owner in-place drain; new-tile initialization copying remains.

All declared measurements are done and accepted. Do not rerun them as pending
research or continue optional testing simply to preserve an old direction.
An additional experiment needs a concrete unresolved implementation decision.

## Evidence storage and verification

Raw aggregate streams are losslessly packed as `raw-runs.tar.gz` in each
campaign: 636 original stdout/stderr members, 95,129 compressed bytes total.
Original per-stream hashes are unchanged. `ARCHIVE.json`, original manifests,
all-round summaries and independent review receipts remain readable.
No compiled executables or per-operation trace files are committed.

For reproduction, use the exact source for that campaign in a detached checkout,
its plan, Rust 1.100.0/Edition2024 and a fresh campaign name. `runner.py` refuses
existing names and changed source. `audit_measurement.py` reads archived bytes;
`audit_census.py` verifies the separate counters/geometry. `R3_ARTIFACTS.json`
binds this final report/evidence set (except itself) by SHA-256.

Shared virtual guest timings are exploratory. CPU affinity is not physical
exclusivity; no PMU, RSS/PSS or single-request service-tail result is inferred.
Internal cross-review discloses authorship and does not authorize merging main.
