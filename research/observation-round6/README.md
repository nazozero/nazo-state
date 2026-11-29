# Issue 34: observations, exact exclusion and dynamic representation

Sixth-round independent continuation, Rust 1.100.0 / Edition 2024.
Branch: `research/34-observation-round6`. Parent: fifth-round R4
`b2d44bb17dd83dab6396c24504306b1cb71eec11`.

## Research question

**Controlling user correction:** minimum necessary computation and best actual
performance are the objective. Originality is optional. Retain an established
algorithm when it is the simplest competitive solution; do not add structures
for novelty, theoretical unification or continuity with earlier research.
The colored-address construction is now a bounded controlled experiment, not
a required architecture. Ordinary non-Clone native values do not require
stable addresses between exclusive operations; inline Swiss controls are
therefore essential, alongside a separately labelled stable-address tier.

Can a dictionary use observations already required by exact lookup to derive
negative termination, legal updates and capacity changes without another
dependent locator, pointer-ranking controller or hidden lifetime assumption?
The cost object is the executed dependency graph and actual memory layout,
not saved metadata bits or abstract owner-transfer counts.

The parent proves closed native-owner representations but finds compiled
implicit maintenance slower than same-layout explicit control and native
SwissTable. This round inherits those proofs and counterexamples; it does not
repeat the exhausted-window or permutation experiment as a new construction.

## Work and evidence contract

1. Derive observation-equivalence and transition conditions, with explicit
   indistinguishable-state counterexamples before claiming a free reuse.
2. Implement a minimal sequential exact dictionary early: arbitrary `Hash/Eq`
   keys, full hash collisions, native non-Clone values, deletion/reinsertion,
   growth and shrink. Charge ownership, hash, allocation and capacity work.
3. Compare the same-source candidate with optimized same-layout controls,
   matched/lean native Swiss and the frozen production Baseline where APIs
   have corresponding semantics. Do not present Baseline as lock-free or
   stable-address without an explicit native wrapper.
4. Measure serially with balanced order, source/binary hashes and essential
   raw data. No binaries or large traces in git. Guest wall time is exploratory;
   no PMU, physical-core isolation or service-tail claims without evidence.
5. Review F's expiry and P's publication conditions separately. A shared byte
   or cache line is not automatically a shared coherent atomic observation.

All new work is in this directory. Other research branches and production
code are unchanged. No merge to main without independent review. Scientific
novelty and a general performance breakthrough remain open hypotheses.

## Recovery

Start with `RESUME.md`, then the selected theory, prototype and measurement
artifacts. Each campaign records its exact source commit. Historical results
are not silently replaced after implementation changes.
