# Recovery checkpoint R1: first complete prototype

Parent #34 is fixed at `1778a60935b851e463d02cc05b3a7b50d20b8fd3`.
Working branch: `research/34-identity-projection-round5`.

Completed: four complete sequential map modes, all using stable native nodes,
full key equality, arbitrary-hash overflow, cached-hash or projected growth,
shrink and explicit refinement. Eight semantic tests pass; strict all-target
Clippy passes. The independent local oracle checks 109,375 incoming requests,
12,870 Hall-deficiency cases and 19,260 future-route cases. P/Q publication
has a scoped adaptive-prefix proof and explicit false-miss/ABA/lifetime controls.
There is no native concurrent map or new accepted performance result at R1.

Next executable step: build a detached checkout of R1, run the source-bound
`measurement/runner.py` small/large/long suites serially, including separate
instrumented census. Five monomorphized controls use the same native Node,
hasher, logical traces and in-place replacement contract. Preserve all rounds.
No benchmark is running at the instant R1 is committed.

Second mathematical direction: unique native allocation addresses can carry
an additional future split bit through #26's exact closed four-owner family.
The initial `pointer_orbit.rs` helper is included as independently tested source,
but is not yet used by the R1 dictionary or timing binary. Integration must be
a new checkpoint with same-layout explicit-bit control; do not credit R1
measurements to that later code.

Only published fixed checkpoints of other researchers may be imported.
Do not edit their branch or weaken the #35 formal-hardware gate.
