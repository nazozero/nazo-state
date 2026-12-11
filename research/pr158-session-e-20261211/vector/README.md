# Session E: reuse the decoded row in Vector truth search

## Baseline and scope

This independent candidate starts at PR #158 commit
`3207c15d75d926846fde6d3e368d4de81a4dca3d`. The fetched main reference is
`6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
Branch: `research/pr158-session-e-vector-row-20261211`.
Only the corrected `src/native/vector.rs` is copied from the session E
combination tree. JSON and Search changes are absent.

## Algorithm

Vector truth search previously decoded a row to compute its graph rank, then
decoded the same row again inside result collection. Collection now receives
the already borrowed row together with the rank. Each truth-scan row is decoded
once for these two stages. Approximate search still decodes a candidate row
when passing it to collection. This removes redundant row interpretation; it
does not change asymptotic search complexity, graph traversal or storage format.

## Counterexamples and invariants

The existing Cosine rank-to-distance bit conversion remains intact. Non-Cosine
collection still calls the original encoding distance calculation: graph rank
and the public returned distance are not interchangeable for every metric.
Floating-point normalization, reduction order, CPU-specific FMA behavior,
epsilon checks, attribute filtering, heap tie keys, final scores and optional
attribute loading retain their original expressions. Row references remain
borrowed from the immutable view. No distance kernel or persistence code is
changed by this candidate.

## Validation status

The parent session reports **74/74 selected checks in the combination tree**.
That report is context only: it does not establish standalone correctness,
independent performance, or an integration-ready benefit for this branch.
This worktree has not been compiled, tested, or benchmarked independently.
Acceptance requires its own functional/feature checks and controlled truth and
approximate-query experiments across encodings, dimensions, filters and ties,
including exact response comparison and CPU, memory and latency measurements.
No measured gain is claimed here.

`tools/source_manifest.py freeze` and `check` record the exact source tree;
they are provenance checks, not runtime validation.
