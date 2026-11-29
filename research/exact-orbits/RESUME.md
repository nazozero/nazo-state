# Recovery entry

Issue #26 is the authoritative latest checkpoint pointer. This branch starts
from `e4743a0748e783bebbd7746edddb78c878ee7ef4` and preserves all inherited files.

## Checkpoint 0: model frozen, work started

Completed: read Issue #26, the parent's contract, R2 acceptance/runbook,
cross-track assessment/interfaces, original K4, exact finite model and S4
relaxation. Exact local compiler is Rust 1.100.0
(`0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5).

In progress:

1. `games/`: Rust safety kernel, complete certificates and independent checker;
   K4/two SAT anchors positive, static coverage/last-hole negative controls.
2. `orbits/`: parameterized closed families with explicitly charged resources.
3. `s4/`: omitted lower/repeated-residue constraints and structural obstructions.
4. Root: inherited cost/identity review, source comparison and synthesis.

Next executable action: compile and run the small proof-producing kernel after
its model and source are saved, independently verify its full certificates, then
freeze one constructive hypothesis. No expensive search has been authorized by
a result; each run must record its own scope and budget.

No claim yet: full numeric `(4,4,1)` feasibility, a scalable original dictionary,
concurrent publication, crash recovery, or engine speedup.
