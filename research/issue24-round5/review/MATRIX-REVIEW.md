# Matrix review before execution

The hardware reviewer independently inspected `scripts/run_matrix.py` and
the contract without executing it. The 40x5 throughput and 12x3 latency
plan, matched trace inputs, source/binary binding, inherited logical affinity,
serial execution and x86-64 perf-event probe layout were accepted.

Two recommendations were resolved before timing:

1. Independent cross-variant checksum checking is in `scripts/summarize.py`.
   It groups family/mode/shape/operations/point probability/seed and requires
   identical returned and final-state digests. This supplements the binary's
   per-operation direct oracle and full final raw comparisons.
2. The runner now records Python exception type/message and completed-row
   position for timeout/parse/assertion failures, as well as retaining the
   existing nonzero-exit stdout/stderr. An incomplete matrix is never accepted.

R2 `61dd7165ba47c46b9b4d5319a7ab79f6ef762913` froze the first runner.
The amended source adds this exception receipt before any timing. It does
not modify Rust or rerun the successful code checks. The actual executed
source SHA must come from `matrix.provenance.json` after execution.
