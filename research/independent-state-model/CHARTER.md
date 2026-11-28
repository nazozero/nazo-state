# Unconstrained original research

Opened 2026-11-29, Asia/Shanghai. Baseline SHA:
`306d40af3cbf2fa591ddc7735064078ce2000903`.

The objective is a substantially original algorithm, data structure or
computational model that materially improves equivalent state-store operations.
The baseline is evidence, not an architectural constraint. Select problems from
mathematical necessity and physical cost. Native typed state, lifetime, time,
visibility, atomicity and durability may be redefined internally; externally
compared semantics must remain equal.

## Rules of evidence

- State the machine model and assumptions before a proof. A restricted theorem
  is not a universal impossibility result.
- Search published primary literature and source, and maintain a claim-by-claim
  comparison. Renaming or composing known mechanisms is not original research.
- Separate hypotheses, derived claims, counterexamples, correctness evidence,
  timing observations, and untested extrapolations.
- Candidate selection may change. Preserve failed paths and the exact reason
  for rejection; do not keep only favorable trials.
- Measure setup, steady state, invalidation, maintenance and reclamation costs
  where they occur. Work moved outside the measured interval is still work.
- The baseline's full contract is not automatically satisfied by a primitive
  microbenchmark. State the tested subset and prohibit whole-engine claims from
  such results.
- Prefer the shortest correct implementation, zero-copy access and lazy reading.
  Extra metadata or indirection must justify its measured physical cost.
- Memory and sync-durable modes are separate. Do not weaken time, ownership,
  callback, conflict or persistence guarantees to obtain a favorable result.
- Save checkpoints before expensive work and at each useful completed step.
  Store only compact evidence necessary to reproduce and interpret the results.
- Main stays unchanged until independent review. Scientific novelty and a
  substantial performance advance remain open questions, not delivery promises.

## Initial question selection criteria

1. Is the suspected cost necessary under the observable contract or only under
   the current representation?
2. Does a candidate remove work, or merely shift it to preparation/writers/GC?
3. What is the strongest established algorithm with the same assumptions?
4. What minimal counterexample would invalidate the claimed improvement?
5. Can the proposed effect be isolated with a small, falsifiable experiment?
