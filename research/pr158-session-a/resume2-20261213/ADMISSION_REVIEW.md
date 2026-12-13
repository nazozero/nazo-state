# Resetting admission source summary — candidate only

Final stage: HOLD. Actual-default and independent CI evidence is now complete;
see `ADMISSION_DECISION.md`. This review preserves the pre-measurement reasoning.

Parent production is PR `e7113e8e`. The held Lua queue change has been removed
from this candidate: its reactor and Lua worker are the original PR bytes.
Only `client/pause.rs` and its new tests change production behavior. No H
observation, access, usage, command catalog, storage or protocol code is changed.

## Ownership invariant

Let N be the number of nonzero values among transition, client pause deadline,
shutdown generation, failover generation and script phase. `sources` counts
their reservations, including publications and retirements still in progress.
Every nonzero replacement reserves before its atomic exchange. The returned old
value alone authorizes retirement. Conditional cancellation retires only after
the exact generation/value was successfully replaced with zero. All these
operations and the aggregate read are SeqCst. Consequently `sources >= N`;
at rest equality holds. A temporary overestimate takes the original slow path.

In particular, cancellation of old generation A cannot remove new generation
B's reservation. If B reserves before A clears, both credits coexist until A
retires. If B publishes first, A's CAS fails. An overwrite retires its displaced
credit after publishing the replacement, not the replacement's credit. This
avoids a shared bool's stale-clear race. Reusing an old nonzero reservation is
also invalid: a concurrent cancellation could consume it before publication.
The model retains concrete negative examples of both errors.

Nonzero-to-nonzero Lua BUSY compare-exchange retains the same reservation.
Pending/Running updates, script scope exit, transition exit, expired pause,
shutdown/failover cancellation and replacement all use the accounted setters.
The original detailed states still determine every slow-path response and wait.
No timeout or generation width is reduced. No process-global state is added.

## Original admission and wake ordering remain

The ordinary path first announces `record.executing=true` with its original
SeqCst store, then reads the summary. When the summary is zero, all detailed
sources are zero in that SC order. A later controller reserves before its
original publication and scan. That scan therefore observes the announced
activity or its completed false store. The existing registration mutex ordering
continues to cover a connection registered after a controller takes its snapshot.

Both original per-command executing stores, the Drop transition check, the
controller mutex/park/unpark, every WaitKind and parser boundary are unchanged.
An activity is not retained across frames. No Release-only exit is introduced.
MONITOR remains an independent check; activation still uses the original
exclusive boundary. Lua Pending/Running/BUSY and malformed controls still use
the original detailed path. Finishing shutdown ownership is unchanged.

The common path is inlined and the original controlled path moved to a cold
function. Unlike held `ad6860c3`, the summary returns to zero after the last
source retires; a past UNPAUSE or script cannot permanently add an idle check.
The change does add reservation RMWs on control transitions and one summary
read while a source is active. Those costs must be reported, not treated as free.
Memory/PSS and exact generated code remain subject to actual-default evidence.

## Evidence so far and limits

- `admission_model.py`: 24 cases, 2,096 reachable states, zero source-invariant
  violations. Both deliberate invalid algorithms have counterexamples.
  This is a finite SC check, not a full Rust weak-memory or park proof.
- Final frozen default service library: 268/268 passed, serial, unoptimized
  test profile. Source digests were frozen before the run and checked after.
  Existing parsing, PAUSE/UNPAUSE, MONITOR, Lua, finishing shutdown and persistence
  controls are included. Four new tests exercise source ownership after
  generation races, independent lifecycle owners, deadline expiration and all
  Lua phases. No default-release performance conclusion follows from these tests.
- The initial seven-test compile preceded the new test file and is only an
  intermediate result; final source identity uses the 268-test run.
- Minimal-feature service library also passed 113/113 on the same frozen source.
- Independent CI, actual O3/ThinLTO/CGU1/debug1 products,
  default TCP/API comparisons, active WRITE-pause reads and post-control idle
  behavior are pending. This candidate is not integrated into #158.

The full old negative ledger and actual failed global acceptance remain in the
adjacent checkpoints. This experiment only addresses A's admission boundary;
native variable-length write accounting and H's observational work stay separate.
