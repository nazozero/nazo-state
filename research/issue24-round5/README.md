# Issue #24: dynamic information representations, round five

Research date: 2026-11-29 (Asia/Shanghai). Status: research ACTIVE;
the bounded round-five proof/experiment work package is complete.

This independent continuation starts from C19
`6a6953abc6a8b16599e3af9fb6bd069d6e64a429` of #19/#24 and reads the published
#32 C4 evidence at `c6e756f72f40f74ea821a45642817abc6c10715a`.
Branch: `research/issue24-dynamic-information-20261129`.
The production baseline remains `306d40af3cbf2fa591ddc7735064078ce2000903`.

The question is how to remove unnecessary information maintenance in a
dynamic representation while charging its information dimension, query
support, update support, and changes of coordinates together. Merely choosing
a sparse or dense container from a measured threshold is outside this task.

## Recovered evidence

- C19 separates future observation, locality redundancy, source rescue,
  query probes, and materialization. Its latest executed source/evidence are
  C17 `d0cb1cee6681e01f514675144830251485543613` and C18
  `d84ecd9934f1c9e827fa2a0bc98a19f7892116d9`. They are historical evidence,
  not newly executed results.
- #32 measures the old #24 sparse cyclic witness on equal low/high pair
  updates that preserve defect support. Dense defects are a retained negative
  result. The operation traces allocate nothing; BTreeMap traversal and
  lookup are visible source costs, not measured PMU events. Its exact
  source, binary and scope are recorded in `prototype/PREDECESSOR-AUDIT.md`.
- No completed historical matrix will be replayed merely for recovery.
- Current user authorization allows reading other researchers' published
  fixed results and creating this independent continuation. Earlier research
  isolation text does not prohibit the expressly requested #32 inheritance.

## Current constructive question

Investigate a complete dense state represented as `x = r + U p`, retaining
raw residual `r`, bounded action coordinates `p`, and selected residual
summaries. A compact logical action with image in `im(U)` can change `p`
without materializing every changed logical coordinate. Native point changes
still change the corresponding raw residual. This is not sparse-defect
storage and does not remove any native-state distinction.

The first candidate joins three ingredients: (1) minimum action image and
input information; (2) a quotient of the interaction matrix between actions
and observations; (3) bounded raw supplementation when the input family has
full rank. Existing low-rank algebra, lazy tags, systematic linear data
structures and incremental view maintenance must be credited. No literature
priority claim is accepted merely from deriving a formula independently.

All proposed formulas are provisional until separate proof review and their
declared executable checks. The source freeze and evidence checkpoints will
identify exactly which claims have been reviewed and executed.

## Work ownership and publication

- `theory/`: constructive proofs and exact scope.
- `prototype/`: dependency-free Rust 1.100.0, Edition 2024 witness and controls.
- `review/`: independent counterexamples, proof and transfer review.
- Root: synthesis, targeted evidence, source binding, native/TTL transfer,
  and publication.

No production source is changed, no main merge is authorized by this work,
and a local passing test is not a full-engine performance result. Hardware
timings, if obtained, are exploratory unless exclusive physical resources
and counters are actually established. Missing counters remain unavailable.

Read `RESUME.md` before continuing. Store only compact measurements and
reproducible sources, not large generated traces or binaries.

## Published-stage navigation

- `REPORT.zh_CN.md`: consolidated Chinese findings and actual limitations.
- `theory/BOUNDED-ACTIONS.md`: bounded dense actions and probe-assisted input.
- `theory/TRANSITIONS.md`: exact overwrite/read/cache-repair criterion.
- `theory/ADAPTIVE-COMPLETION.md`: exact affine-leaf condition, finite minimax
  recurrence and strict cost5-versus6 example, independently reviewed;
  proof-only and not an efficient-planning claim.
- `theory/CROSSING-PARTITIONS.md`: closed interacting dense family.
- `theory/DYNAMIC-MEMBERSHIP.md`: exact current-key insertion, deletion,
  reclassification and fixed-reference feedback, with representation costs.
- `theory/MULTIPERIOD-FEEDBACK.md`: shared gcd images and exact correction
  dimension in every field characteristic; independently reviewed, proof-only.
- `theory/INCIDENCE-COORDINATES.md`: current-incidence derivatives, fixed-tree
  locality, general invertible-coordinate support and charged migration.
- `boundary/`: separate minimal fixed-tree native source; consult the latest
  recovery/evidence to determine which gates and measurements have executed.
- `review/`: separate proof, source, native-witness, code-generation and
  numerical review, including collaborative-authorship boundaries.
- `evidence/checks.json`: ten new Rust tests, compiler gates, and 6,432
  independent truth-table configurations.
- `evidence/matrix.jsonl`: all 236 first-stage hardware aggregate rows.
- `evidence/matrix.provenance.json`: fixed code/binary/environment and errors.
- `evidence/summary.json`: exact arithmetic summaries and cross-variant checks.
- `evidence/dynamic-checks.json`: four additional native-key tests and gates.
- `evidence/dynamic-matrix.jsonl`: all 104 dynamic native aggregate rows.
- `evidence/dynamic-matrix.provenance.json` and `dynamic-summary.json`: fixed
  code/binary binding and all 52 matched input groups, including negative cases.
- `evidence/boundary-checks.json`: three new fixed-tree native tests and gates.
- `evidence/boundary-matrix.jsonl`, its provenance and summary: all 141 new
  geometry rows and 47 matched triples, including the tree's adverse cases.
- `review/BOUNDARY-NUMERICAL-REVIEW.md`: independent full numerical replay
  from retained aggregates, without another benchmark execution.
- `evidence/final-integrity.json`: protected historical blobs, frozen source,
  evidence and actual binary identities; production remains unchanged.
- `NEXT.md`: precisely scoped continuation after the dense-reference reversal.

These are bounded current-stage results, not a completed general state
engine. See the latest recovery entry for the separately scoped dynamic
membership and boundary-coordinate continuations. Old source/evidence stays
immutable at its SHA. Original source-freeze language in individual proof or
crate handoff documents is historical; the latest evidence and independent
reviews above determine what has actually been executed and accepted.
