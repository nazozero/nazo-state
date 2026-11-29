# Independent root review of the finite-phase model

2026-11-29. The root reviewed `phase_inventory.py` separately from its author and
reran the final program to a separate output path. This is internal independent
model review, not external scientific review, a Rust memory-model proof, or Lean
verification. No performance experiment was added.

The rerun is byte-identical to `results/phase-inventory.json`, SHA-256
`aad504188fbeea5ec126c6dd42d7817e91c965bf6ee20a4757fb81a1cdcedc4a`.
The JSON's script hash matches the reviewed script. Three positive cases exhaust
18,765 states and 85,916 transitions, below the configured state cap; none
reports a violation. Four negative controls produce the stated short traces.
Two explicit operational cycles were checked with both actors taking steps.

## Details checked

- All 28 quiescent single-slot combinations of the finite deadline classes
  satisfying lower<=actual and dirty-or-installed coverage are enumerated;
  Cartesian products supply 784 initial states for each two-slot case.
- Shared-word and separate-word packing are both represented. The latter is
  an abstract two-word configuration, not a claim about the physical cache layout
  of two adjacent Rust slots.
- A leaf critical section is one atomic model action. Its completion is separate
  from heap installation, and writers can interleave between them. The positive
  graph contains states that actually require the pending-snapshot disjunct, so
  this branch of the invariant is exercised rather than vacuous.
- An `owed` ghost bit tracks an initially due record incarnation. Every writer
  assignment cancels that old incarnation's stability premise, including an
  assignment with the same numerical deadline. This avoids falsely treating a
  new replacement as an unchanged original record.
- Successful completion is absorbing, and ineffective writes/pauses are omitted.
  Omitting stuttering does not grant the cleaner service: the progress claim
  still assumes it gets enough successful actions and eventually completes its
  lock acquisitions. It is not an elapsed-time or lock-fairness claim.
- Counts distinguish W+N+1 grouped abstract actions from W+2N+1 microsteps that
  split leaf repair and heap installation. Maximal observed positive counts are
  respectively 4, 6 and 7 microsteps, matching the configured finite bounds.
- The Python model selects the minimum of a key array. It models the abstract
  heap choice and coverage, not an O(log N) Python implementation; the separate
  complexity argument assumes an actual indexed heap with logarithmic repair.

## Negative controls isolate assumptions

Dirty processing that installs a still-due key, or a cutoff advanced within a
phase, makes N=1 contribute both a dirty action and a root action. Direct writer
heap installation is tested with due-only writes, preserving the other coverage
premises while replenishing the root inventory. Resetting the cursor discards
progress and permits a repeatable cycle that leaves the protected second slot
due indefinitely. These traces are not defects alleged in the current full-sweep
Rust implementation.

The cycle projection removes only verification counters, not an operational
generation or cursor. Its start/end operational state therefore repeats, while
the counters increase. The one-slot writer-heap cycle proves unbounded current
phase work; it has no protected cold target and is not described as a separate
cold-record starvation witness. The two-slot cursor-reset cycle does have such
a protected target.

No blocking defect was found for these finite-model claims. The parameterized
argument and source-level lock/ordering interpretation remain separately stated.
Dynamic capacity, moving slot identity, multi-cleaner takeover and durable
restart are outside this model, and it does not establish algorithmic novelty.
