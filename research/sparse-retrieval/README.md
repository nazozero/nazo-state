# Sparse dynamic retrieval research — Issue #27

Independent branch: `research/27-sparse-retrieval`.
Fixed parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Date: 2026-11-29 (Asia/Shanghai).

The parent's minimum-cut theorem is an exact **evaluation tool**, not this
task's proposed new data structure. This directory studies the relationship
between redundancy, sparse updates, restricted raw access, shared query
support and changing availability. All raw symbols remain independent.

## Scope and isolation

- Only this directory and Issue #27 are writable research targets.
- Do not inspect or take over live Issues #19/#22/#23/#24, their branches,
  workspaces or searches. The parent references #19 only at fixed
  `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120`; its H=5 search is not run here.
- Exact Rust **1.100.0**, Edition **2024**. Independent Python finite oracles
  use the standard library. Parent proof/code files remain unchanged.
- Mathematical discovery, construction, prototype, mature algorithm and
  complete engine are separate gates. No engine speed claim follows from a
  scalar retrieval construction. No automatic merge to main.
- The target raw cell is inaccessible by model assumption. Ordinary direct
  array access is the one-probe control when it is permitted.
- Charge encoder construction, field width, value-dependent state, support
  discovery/storage, update reads and writes, availability maintenance and
  retained transcripts separately. Fixed index routing does not solve exact
  arbitrary-key lookup or Rust native-value ownership.
- Credit graph codes, projective geometry, erasure decoding and graph cuts.
  A new scoped theorem in this project is not a worldwide priority claim.

## Current results and reading order

Start with the substantive [Chinese report](REPORT.zh_CN.md), then use
[VERIFY.md](VERIFY.md) for reproduction or [RESUME.md](RESUME.md) to continue
the next mathematical task. Issue #27 links the exact current commit.

| Direction | Authoritative proof | Independent review / evidence |
|---|---|---|
| Uniform three-unavailable encoding, fixed field, sharp capacity and exact local reads | [UNIFORM_THEORY.md](algebra/UNIFORM_THEORY.md) | [UNIFORM_REVIEW.md](verification/UNIFORM_REVIEW.md), [receipt](algebra/receipt.json) |
| Four-unavailable encoding, product exponents, alphabet growth and all-H exact local reads | [FOUR_UNAVAILABLE.md](algebra/FOUR_UNAVAILABLE.md) | [FOUR_ERASURE_REVIEW.md](graph/FOUR_ERASURE_REVIEW.md), [receipt](algebra/four-receipt.json) |
| Redundant-row locality and sparse compression rigidity | [COMPONENT_COSTS.md](graph/COMPONENT_COSTS.md) | [graph receipt](graph/component-costs.json) |
| Two-hint dynamic Whitney recoding | [WHITNEY_SWITCH.md](graph/WHITNEY_SWITCH.md) | [WHITNEY_REVIEW.md](verification/WHITNEY_REVIEW.md), [Rust histories](graph/whitney-switch-rust.json) |
| Same-raw-count space/read comparison | [BIPARTITE_COMPARATOR.md](graph/BIPARTITE_COMPARATOR.md) | [comparator receipt](graph/bipartite-comparator.json) |
| Joint query supports and two-target hardness | [BATCH_THEOREM.md](BATCH_THEOREM.md) | [BATCH_REVIEW.md](verification/BATCH_REVIEW.md), [batch receipt](verification/batch-receipt.json) |
| Prior-art boundaries and product-exponent simplification | [PRIOR_ART_REVIEW.md](verification/PRIOR_ART_REVIEW.md) | Source sections and bounded search log in that file |

The current uniform construction works for arbitrary H over one fixed field;
its exact local-probe theorem excludes H=4, where a 12-to-11 counterexample
is retained. The four-unavailable construction uses gains alpha^(u*v),
ord(alpha)>3H^2; its exact theorem covers every H>=3. Every raw-unavailability
claim assumes all hints readable. Neither result is a complete-engine speed
claim, and the two-hint nonlinear capacity premise is a globally fixed
dependency footprint, not merely two observed changes on an individual update.

## Evidence, history and storage

[MANIFEST.json](MANIFEST.json) binds this directory and the inherited source
files used by the checkers. It excludes itself; its enclosing Git commit
authenticates the manifest. The older graph/MANIFEST.json remains a separate
unchanged C2 snapshot. Independent checkers that repeat the same configurations
are not added together as wider instance coverage.

[algebra/THEORY.md](algebra/THEORY.md) and [algebra/PLAN.md](algebra/PLAN.md)
describe the **historical C1 greedy construction**. Its actual matching Rust
source and receipt are in commit
`6fb2acf21248360c284dba0eadea093d696608c7`; the present gain_family.rs and
receipt.json implement the superseding uniform family. Do not combine the old
proof with the current source or count the old batch as additional current
coverage. [HYPOTHESES.md](HYPOTHESES.md) is the initial frozen research plan;
[JOURNAL.md](JOURNAL.md) records subsequent decisions and counterexamples.

The initial [baseline checker](verification/BASELINE.md) compares full q
enumeration, full-domain adaptive decision-tree optimization and the frozen
Rust cut implementation on 660 cases. Later families have their own complete
declared query domains and receipts; see the report's evidence table.

Root alone commits/pushes and updates Issue #27 after each effective stage.
Only compact reproducible receipts and representative certificates belong in
Git; binaries, scratch batches and timing outputs remain outside the tree.
No background search or main merge is part of the current checkpoint.
