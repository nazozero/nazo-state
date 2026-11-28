# Concurrency and transaction research

Tracking issue: <https://github.com/nazozero/nazo-state/issues/2>.

Fixed baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
Independent branch: `research/concurrency-transactions-20261129`.
Research toolchain: **Rust 1.100.0**, not the baseline's older minimum version.

**Phase 1 conclusion:** [RESULTS.md](RESULTS.md). Fixed scalar reads can avoid
shared synchronization writes, but both tested atomic candidates lose to competent
pair locks on write-heavy workloads. The AR variant is rejected by a weak-memory
counterexample. No original general algorithm or complete-engine win is claimed.
The research program remains open; the next gates are generic ownership and
durable publication. [Draft PR #9](https://github.com/nazozero/nazo-state/pull/9)
contains the reviewable checkpoints and is not merged.

Evidence: [baseline audit](baseline-audit.md), [theory and prior art](theory.md),
[pinned reference source](reference-source.md), [kernel proof/review](kernel-review.md),
[models and counterexamples](models/README.md), [measurement review](measurement-review.md),
and [kernel reproduction](kernel/README.md).
Result audits: [first matrix](results-review.md),
[targeted matrix](results-matrix-2-review.md), and [claim review](claim-review.md).

Start with [STATUS.md](STATUS.md) when resuming. This directory records hypotheses,
proof assumptions, executable counterexamples, small reproducible experiments,
and rejected paths. A prototype is not a production replacement. No originality
or speedup claim is accepted before comparison with prior art and equal semantics.

## Scope and first-round isolation

The first round uses the fixed baseline and published prior art. No candidate
output from the separate data-layout, expiry, or other parallel research tracks
is an input. Theory, baseline-source audit, and executable-model work are delegated
within this concurrency study; each records its own assumptions and findings.

The baseline contract includes linearizable single-key operations, declared-key
transactions, exactly-once mutation callbacks, borrowed native values, owned value
return on removal/replacement, logical TTL, and optional sync-before-publication.
Removing any of these constraints must be explicit in an experiment's scope.

## Initial falsifiable directions

1. **Packed atomic cells and validated snapshots.** For a fixed set of small
   integer values, encode value, generation and writer ownership in one atomic
   word. Lock the transaction's cells in order; publish only after all cells are
   reserved. Readers use loads and double collection without shared writes.
   This combines known strict two-phase locking and snapshot validation; it is
   **not claimed to be a new algorithm**. Test whether eliminating read-side RMWs
   compensates for validation, generation space, retries, and writer spinning.
   Native arbitrary-size values, deletion ownership, TTL and WAL are separate
   obligations, not covered by a small-integer kernel.
2. **Borrow lifetime separation.** Protect pointer reachability separately from
   transaction visibility, using immutable versions and reader-local lifetime
   announcements. Compare the remaining cost with epochs, hazard pointers, RCU,
   distributed reader indicators and reference-count schemes. Attempt to refute
   any promise of simultaneously invisible readers, immediate owned removal,
   bounded reclamation and progress under indefinitely stalled readers.
3. **Dependency-scoped durable publication.** Replace a universal durable
   completion frontier only if independent write footprints can retain atomic
   recovery and sync-before-publication ordering. Investigate per-domain logs or dependency
   certificates; count all additional persistence barriers, decision records,
   and recovery work. Existing group commit and dependency-ordered logging are
   prior art. A volatile release store is never a durability barrier.

## Acceptance gates

- State the object/API and memory model for each proof and measurement.
- Record counterexamples and negative controls, including ABA, partial commit,
  callback re-execution, reclamation and early durable acknowledgement.
- Model checking is bounded evidence, not an unbounded proof.
- Benchmark the same operation with the same key footprint, values, conflict
  pattern and durability. A restricted kernel cannot establish a whole-engine
  win over Valkey, Kevy, Papaya or scc.
- Preserve only essential aggregate data and reproduction code in git.
- Commit and push independent checkpoints; update the issue and recovery state.
- No merge to main without independent review.
