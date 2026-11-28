# Claim and next-stage review

Reviewed `README.md`, `theory.md`, `STATUS.md`, the model results and the
restricted kernel after the independent first-round designs were frozen.
This review uses this concurrency study and its existing primary references;
it does not read another parallel research track's candidate outputs. No local
CPU tests or performance runs were performed during this review.

## Claims the evidence supports

| Claim | Assessment and required scope |
|---|---|
| Packed cells remove shared read-side RMWs | Supported for the fixed scalar kernel's source path. Reads still perform atomic loads, can retry, and incur ordinary cache traffic. It says nothing about generic-value lifetime protection. |
| Ordered reservation plus stamped double collect is an original algorithm | Unsupported and correctly disclaimed. Two-phase locking, versioned validation and atomic snapshots are prior art. A useful composition or measurement is not a field-first invention. |
| The SC kernel is a general state-engine replacement | Unsupported and correctly disclaimed. Its objects are permanent cells holding `u32`; it lacks dynamic lookup, TTL, owned removal, arbitrary borrowed payloads and persistence. |
| AR is sufficient because local conservation tests passed | Refuted. The IRIW witness has valid local observations but no common global order. AR is correctly excluded from accepted comparisons. |
| A bounded Loom pass proves the Rust memory-model algorithm | Unsupported. The capped IRIW searches and missed negative-control executions make this limitation concrete. The fixed RA witness checker validates one listed execution, not the entire C++ model. |
| Invisible readers make reclamation free | Refuted under the stated unannounced, arbitrarily stalled reader assumptions. Retention, announcements, external quiescence or a real lifetime restriction must pay the cost elsewhere. |
| This phase surpasses Valkey, Kevy, Papaya or scc | Unsupported. No equivalent full-engine experiment or general implementation exists in this phase. The matched cell control isolates a narrower mechanism. |

The publishable research result at this point is a set of explicit hypotheses,
reproducible negative results, scoped correctness arguments and mechanism
measurements. Neither the IRIW pattern nor the ownership/reclamation constraint
should be called a newly discovered general theorem. No global novelty claim is
justified by the current, deliberately non-exhaustive prior-art search.

## Qualifications to carry into further work

### 1. An atomic word is not a complete ordering specification

Theory direction A says a successful scalar atomic operation supplies a
linearization point. Its argument should name the assumed atomic-register
specification and ordering. The accepted kernel uses SC. Do not transfer that
argument to a cross-location composition merely because each location is
atomic: the rejected AR variant is precisely the counterexample. Rust's
[Ordering documentation](https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html)
distinguishes matching Acquire/Release edges from SC's common order.

The 31-bit generation is also a finite operating budget, not a reclamation
solution. At a hypothetical one million generation advances per second on one
cell, `2^31 - 1` advances last about 35.8 minutes. Exhaustion is safely rejected
in this kernel. Production suitability needs an explicit lifecycle/reset/reuse
rule and its proof; silently allowing wrap would invalidate validation.

### 2. Lifetime sessions change where the API pays

The baseline accepts arbitrary native values without `Clone`, borrows them
during callbacks, and returns owned old values on removal/replacement. A guard
protecting an old version does not allow returning ownership of the same `V`
while that version remains borrowed. Waiting, cloning, returning `Arc<V>`, or
introducing a deferred-removal handle are different choices; the last three
cannot silently replace the current contract.

A session may amortize registration, but its entry/exit, reader-visible shared
metadata, retained bytes and writer waits belong in the comparison. A suspended
callback cannot be made safe by merely declaring a timeout: storage cannot be
reclaimed while a valid reference remains usable. The theory's narrower
indistinguishability argument and its separate qualification of the ERA theorem
are appropriate; do not expand either into an unrestricted impossibility claim.

### 3. Durable publication is stricter than durable acknowledgment

Direction C's downward-closed acknowledged set is a useful recovery invariant,
but **it is not by itself the baseline contract**. The baseline also requires
sync before publication to concurrent readers. Any follow-up implementation
must preserve:

`observable(T) => the complete atomic effect and required recovery evidence of T are stable`

as well as the declared acknowledgment and dependency conditions. “Recovery
evidence” does not necessarily mean a new decision record or an extra sync;
the selected framing/commit representation must define it. Exposing unsynced
values and later waiting for dependency closure would be a different API even
if acknowledged transactions recover correctly.

The logical replay dependency relation must be defined before optimizing its
encoding. After-image logs, command replay and multi-stream atomic records need
different dependency information. A metadata compression claim must count
certificate construction, membership validation, references, retention and
recovery traversal, not just the bytes of a successor's pointer.

### 4. Grouping descriptor decisions is a constant-factor hypothesis here

Direction B appropriately retains validation for every key. With `d <= k`, its
`O(k+d)` access count remains `O(k)`. It may reduce repeated decision loads, but
does not establish an asymptotic improvement over a full key scan. MCAS,
descriptor decisions, immutable versions and double collection remain the prior
art. The old-version path is rejected until its writer read dependencies survive
the CE5 serialization-cycle test.

## Next decisive falsification steps

1. **Global-order check before weaker atomics.** Use a model capable of
   expressing the concrete IRIW reads-from witness; retain IRIW, store buffering,
   overlapping commits and multiple observers as negative/positive controls.
   A proposed weaker ordering is rejected if any accepted operations lack one
   real-time-consistent abstract order. x86 timings cannot discharge this gate.
2. **Forced reuse and ownership.** Use deliberately tiny generation space and
   bounded arenas; pause a borrower before dereference, concurrently replace or
   remove its value, then resume. Include a non-`Clone` payload, destructor
   observation and once-only callback counters. Reject escaping references,
   premature ownership transfer, ABA, double drop and retrying user callbacks.
3. **Session cost under a stalled reader.** Hold one session indefinitely while
   writers retire values in both related and unrelated domains. Record retained
   bytes over time, writer progress and required backpressure. This distinguishes
   a real reclamation improvement from moving cost out of the timed lookup.
4. **Specify durable semantics, then enumerate crash boundaries.** For two
   streams and one cross-stream transaction, enumerate append, successful sync,
   publication and acknowledgment boundaries; remove each unsynced suffix in
   turn. Reject partial transactions, lost acknowledged effects and visibility
   before required sync. Process-kill recovery and a modeled sync event remain
   separate from hardware power-loss claims.
5. **Falsify dependency compression.** Compare an explicit certificate format
   with the cited SiloR/Taurus controls on chains, diamonds, fan-in and dense
   dependencies. Count all encoding/lookup/recovery work and retained metadata.
   If the representation only renames a vector or shifts its full cost to a
   shared ancestor object, classify it as a known implementation tradeoff.
6. **Evaluate a generic implementation only after those gates.** Preserve
   complete key footprints, TTL observation time, callback cardinality, native
   ownership and sync-before-publication in one end-to-end comparison. Until
   then, report the cell-kernel measurements as restricted mechanism evidence.

The unresolved lifetime and durable directions are correctly open research
questions. A decisive rejection or a sharply stated bound is sufficient to
finish an individual experiment; it is not evidence that the overall original
algorithm objective has been achieved.
