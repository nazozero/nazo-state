# Second-stage results and continuing theory

Research date: 2026-11-29, Asia/Shanghai. Source C17:
`d0cb1cee6681e01f514675144830251485543613`.

## Actual one-run outcome

The declared `scripts/run_extensions.py` execution completed successfully
from C17. Its source gate verified every compiled Rust source and both new
Python checkers against that exact commit. `evidence/extensions.json` retains
full hashes, commands, compiler identity, stdout and compact result objects.
All six commands passed without failure or timeout.

Both the future-observability and independent-bounds researchers separately
read the evidence without rerunning any command. They confirmed the source
HEAD, the reviewed periodic/checker hashes, all six pass statuses, the
four-new/nine-filtered Rust test selection, and all reported finite counters.

| Executed scope | Actual result |
| --- | --- |
| Compiler | Exact Rust 1.100.0, commit 0ef1bc386059596dada8fb65b50425aab2ea637a, LLVM 23.1.5 |
| Formatting / integration lint | Passed; all-target Clippy denied warnings |
| New periodic module | Four tests passed; nine C15 tests explicitly filtered out |
| Binary periodic state/background coverage | 34,880 instances, all specified point flips, plus the declared six mixed-history cases and zero-defect/carry checks |
| Partition theorem checker | 4,196 exhaustive binary matrices and 368 deterministic weighted-field matrices |
| Weighted migration checks | 13,692 cases across three nonnegative read-cost patterns |
| Periodic migration checks | 140 cases: 104 with active source factors and 36 inactive |
| Independent read-mask oracle | 76,504 subset-feasibility decisions by direct rowspace containment |
| Decoder checks | 202,070 raw-vector cases |
| Higher-frame matrices | Nine cases over F2,F3,F5; rank, compatibility, directions and support assertions passed |
| Translated correlations | 156 exact raw/formula comparisons |
| Explicit canonical-path repairs | 343 route/amplitude cases, checking every constant gauge |

The second-stage evidence does not rerun or replace C15's completed evidence.
The old 228-case timing screen, graphic certificate producer, #22/#23 tracks
and production-engine baseline were also not executed or modified. Cargo's
elapsed output records provenance only; no timing comparison was performed.

## Interpretation

The periodic witness now gives executed correctness evidence for a dense
periodic core plus arbitrary current defects. The model supports every raw
point change and raw point/coefficient query; its fast query regime is small
current defect support. High arrays remain present because future ordinary
updates can reveal them. It does not assert that d residual values replace
the complete raw state or that sparse support is preserved by every input.

The migration checker uses an independent feasible-subset oracle. Its pass
corroborates the new exact optimizer for old partition summaries, including
zero-cost probes and nonbinary coefficient normalization. The higher-frame
check corroborates the all-characteristic rank proof and explicit repair
barriers in its declared finite sample. Neither is an enumeration proof of
arbitrary parameter sizes or a lower bound outside its stated access model.

The prior static reviews retain their exact pre-run hashes and prospective
language. This result record is separate so that a later reader can distinguish
proof review, source publication and actual execution. No correction/retry was
needed in the second run. The pre-run GF(2) coverage repair remains recorded.

## The research continues beyond this prototype

Two further proof packages are being developed and independently reviewed:

1. A future-visible coefficient language can require more retained aggregate
   directions than the current fixed mixture. Keeping that future span can
   make genuine structured bulk mutations local without period re-encoding.
   This must be distinguished from a representation-only rebase that leaves
   raw values unchanged.
2. A one-write representation's reachable-state count, not only its number
   of slots, is constrained by its logical update directions. Classical
   Hamming-graph edge bounds provide a self-contained route to a necessary
   amount of noncanonical encoding freedom. The equality/rigidity cases and
   nonlinear counterexamples require precise additional hypotheses.

Those results are proof-only at this checkpoint; no corresponding new Rust
implementation or finite test is claimed. The next source/report must state
their review status and cite their classical graph/entropy and sparse-periodic
antecedents. The program remains **ACTIVE**.
