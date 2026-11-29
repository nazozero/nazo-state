# Local publication and scoped native ownership — Issue #33, round six

Independent continuation from `94f52885509d9a7ae08798ee3c8f7d790ca2bac7`.
Branch: `research/33-local-frontier-round6`. Rust 1.100.0, Edition 2024.
All parent evidence and production code remain unchanged. No main merge.

## Governing priority correction

The user explicitly corrected the objective during this round: minimize necessary
computation and achieve the best actual performance. Originality is optional,
not an acceptance criterion. Keep a well optimized existing method when it wins;
do not preserve a prior construction, snapshot capability, or unifying theory
at the expense of the shortest correct ordinary path. The actual Baseline and
simple competent controls govern selection. Descriptor research is restricted
to already useful proofs/counterexamples unless a concrete need justifies more.

The early native prototype is preserved at
`59ad097fcabea3370b0388837f209240be795371`. Its 24-process, 30 ms development
smoke is an execution/measurement check, not a performance result: one repeat,
low tail sample counts and separate worker start times forbid a winner claim.
It exposed costs that motivate the final experiment, not a requirement to keep
the candidate. Final measurements use a common coordinator start instant.

## R0 research questions (no result claimed here)

1. Baseline ordinary reads are callback-scoped; update/transaction callbacks run
   exactly once under isolated dependencies, and insert/remove return an owned
   old value synchronously. Full snapshots, persistent old-version guards and
   expected-whole-View CAS belong to the C4 research API, not Baseline.
2. Can a same-slot permission transition from directory lookup to one native
   object permit in-place local publication, while the replacing operation
   itself carries the exact death obligation until synchronous completion?
   This would have no global Root, no per-update full metadata copy and no
   history inventory. A paused directory lookup can still block its shard;
   a paused projected borrow must still delay the particular owning return.
3. In a separately stronger helpable protocol, can consuming every expected
   installation identity close future descriptor installation? Existing
   exposure count zero alone is insufficient. Keep this model separate from
   the ordinary implementation; it is not evidence of an implemented MCAS.

Distributed reader announcements, hazard protection, strict two-phase locking
and multiword CAS are known techniques. The candidate's exact scope and proof
obligations, not renamed components, define the research contribution. No
world-priority claim is made. Same-layout locked/scoped controls and the actual
Baseline must be measured, including adverse paths and native destruction.

Navigation: [recovery](RESUME.md), [experiment contract](EXPERIMENTS.md),
[contract audit](review/CONTRACT_AND_COMPATIBILITY.md).
