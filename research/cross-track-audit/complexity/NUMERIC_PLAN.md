# Independent review of the frozen #19 measurement record

Source checkpoint: `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120`.
Measured source: `3f6ebc0462f7226d4aa4c60ae2fca5e7c7d98e3b`.
The original investigation is unfinished and is neither resumed nor modified here.

Run `python verify_screen.py FROZEN_REPOSITORY OUTPUT_JSON` only after this
checker has been published on #21. It imports no original checker or candidate.
It reconstructs each of the 36 deterministic traces once, independently decodes
all 228 sample records, and checks all 933,888 indices/times, quantiles, outcome
digests, lazy-log counts, hint-maintenance counts, matrix coverage and source
fingerprints. It does not execute any benchmark or read an original live workspace.

All retained repetitions enter descriptive medians/ranges. Report active plus
final drain, constructor plus required support setup, and whole-child wall time
separately. A source audit will explicitly locate unmeasured teardown/allocator
costs rather than invent a complete lifecycle time. Missing Nazo allocation/PMU
metrics remain missing. A digest is an arithmetic consistency check, not a
collision-free correctness proof or validation of the original binary.

Expected work: a few million reference operations and under one million sample
decodes, no solver search and no timing matrix. On interruption, discard only the
incomplete audit output and rerun this deterministic checker; original evidence
is immutable. Save failures and corrections. Original binary replay is not part
of this audit. Mathematical proofs and counterexamples are separate gates.
