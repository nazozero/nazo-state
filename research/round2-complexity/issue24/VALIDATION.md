# New evidence plan for Issue #24

These checks concern the new mathematical constructions only. The completed
228-case parent screen and graphic certificate are retained unchanged. There
is no timer-based performance experiment, solver call, engine comparison,
or claim of exclusive hardware here.

## Completed first execution

The C15 source `544862f8652e6e9621567d6999e9c80831fbe036` was executed once.
All seven commands passed, including all nine Rust tests and warnings-denied
Clippy. The three bounded mathematical checkers passed their declared scopes.
See `evidence/checks.json` for exact results and source hashes, and
`REVIEW-ROOT.md` for interpretation. Do not rerun the completed source-freeze
matrix merely because a session resumes. The commands below are the historical
run specification, not a new pending instruction.

## First source freeze

After the C15 source checkpoint is actually published and checked out, run:

```sh
RUSTUP_HOME=/workspace/scratch/2e9d55551e95/toolchain/rustup \
CARGO_HOME=/workspace/scratch/2e9d55551e95/toolchain/cargo \
python3 research/round2-complexity/issue24/scripts/run_checks.py \
  --cargo /workspace/scratch/2e9d55551e95/toolchain/cargo/bin/cargo
```

The driver creates `evidence/checks.json` exclusively and verifies every
checker/prototype source byte against HEAD before execution. Existing output
is never overwritten. It records the full compiler identity, source hashes,
commands, exit statuses, compact results and any failure. Each subprocess
has a 60-second bound. On a failed or timed-out command, stop and retain the
record. A timeout establishes no mathematical negative. A correction needs a
new published source and a different output filename before another run.

Only exact Rust **1.100.0**, Edition 2024 is accepted. It was independently
installed for this continuation from the official distribution and identifies
as `0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5.
The earlier environment's missing compiler is historical; old successful
builds are not presented as new executions.

## Finite scopes

| Check | Published bound / obligation |
| --- | --- |
| Rust format, tests, Clippy | Safe dependency-free sequential witness crate; warnings denied |
| Cyclic raw-value witness | Every binary initial pair at half-length q=1,2,3 and every single-coordinate flip; separate deterministic 64-lane histories at q=3,7,16,63,256; support cancellation and ordinary-carry counterexample |
| Connected torus witness | Five tests: every translated correlation and raw edge after bounded mixed updates over F2,F3,F5,F7 at L=3,4,5; exact frame transfers; cancelled support; nonzero invariant background; one-write quotient-neighbor counts |
| Transition supplement planner | Every GF(2) subspace for n=1..4; independent indistinguishability, coset weight, quotient-subspace planning and membership decision tables |
| Polynomial ideal rank | All fixed binary residue pairs for q=1..7 (21,844 cases), building the original length-2q output map directly; all square-zero basis pairs for q=1..16 |
| Future signatures | 6,400 binary two-form configurations, 102,400 initial states, 495,616 one-step transitions; exact behavior-class counts; ten GF(3) rank-three families and 103,518 transitions; rotation/reset closures n=1..9 |
| Independent ideal rank | All 5,460 binary residue pairs at q=1..6, constructing quotient-ring rotation columns rather than the original output map |

The two rank checkers use different matrix construction and elimination
implementations. Their common finite subset is an intentional independent
cross-check, not a rerun of a historical experiment. Their finite evidence
does not replace the general polynomial-ideal proof.

Both Rust modules are included in C15. Unfinished agent files must not be
silently added to a source freeze or included in successful-check claims.

## Interpretation

Passing establishes consistency of the stated identities and implementation
in these finite scopes. The general statements rest on written proofs and
independent review. No Lean kernel was run, no full native-engine contract
was implemented, and no hardware advantage follows from operation counts.
Initialization, map metadata, basis coefficients, ordinary input parsing,
native identities, observers, destruction and persistence remain explicitly
separate costs in the mathematical reports.

The research remains active after these checks. The next step is further
theory on changing sparse representations and necessary locality redundancy,
not automatic promotion of an early prototype to a finished algorithm.
