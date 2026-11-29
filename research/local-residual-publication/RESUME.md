# Recovery entry

Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Branch: `research/issue-25-local-residual-publication`.
Tracking Issue: https://github.com/nazozero/nazo-state/issues/25

## Current checkpoint

Checkpoint 6 preparation: accepted C5 results are retained; new observable-domain
proof, hidden-root replacement implementation and independent oracle extension
are saved before their expanded verification. The source has passed 12 focused
Rust tests, format and warning-free Clippy. Do not infer that the new independent
replacement histories/model have passed until their receipts are present.

Published recovery history:

| Checkpoint | Commit | Scope |
|---|---|---|
| C1 | `c12c05d3e2414a8648c7321948ea97bf7018dacf` | Frozen isolated hypotheses |
| C2 | `d8ecf95ec6dc5be7dfb0654ce3f6dcb51db38606` | Parent controls, independent history oracle |
| C3 | `e8027acc431cba2ae07bafabdabc1768db010dba` | SC residual theory and first Rust |
| C4 | `44e25bcb3f812abaf089777453fa221fd8bc2cd0` | Boundary evidence; anchor source frozen |
| C5 | `b77046b589a97f2d6d25d206fdb6044bfe5232a7` | Anchor evidence; batch and colored models frozen |

Accepted evidence includes 161,163 C-model states / 17,927 positive abstract
histories, 8,752,136 boundary label checks, 54,828 anchor-model states / 9,536
positive abstract histories, 1,200 actual counter Rust histories and 144 actual
anchor Rust histories. The C5 portable run completed all 16 commands. Its batch
checks cover 21,837 weighted scalar updates and 5,906 distinct-handle permutations;
fixed disjoint-owner models admit 1,374 positive histories. Exact scopes and
source hashes are in `results/` and the accompanying source review.

The new hidden-root construction narrows the observable residual cover to the
visible target. Last-edge installation commits a scalar replacement in exactly
L shared data stores, with no settlement, separate publication store, route
preflight or allocated path. The balancing root is not a public row. This is
fixed-capacity scalar state, not a dynamic dictionary or reclaimed native arena.

## Next executable actions

1. Run the newly frozen portable acceptance entry:
   `python3 research/local-residual-publication/verify.py --out /tmp/issue25-replacement-verification`.
   It runs all three actual Rust history harnesses, the direct-array oracle,
   12 crate tests, lint/format, operation counts, old/new oracle reference
   controls, targeted anchor negatives and the new observable-domain model.
   Each subprocess is capped at 60 seconds. Raw histories and binaries stay in
   that separate output. The larger C/anchor/batch/colored models were already
   accepted from C5; `--models` is a complete replay, not required merely to
   repeat unchanged accepted evidence.
2. Preserve compact new receipts, update `REPORT.zh_CN.md`, and mark exact
   scope/stage. Inspect hidden-root additional-load control and generation
   wrap / late-anchor negative witnesses instead of weakening their contracts.
3. Final review must bind the actual source, not inherit approval from an older
   source hash. Keep source manifests from different accepted checkpoints
   distinct. Save the results and final next-action plan before ending work.
4. Investigate overlapping paths and writer operand commitments; independent
   colors alone do not solve overlapping physical edges. Extend native values
   only after a precise borrow/retire state is specified. Batch publication has
   a parameterized proof and finite Python construction, not a Rust transaction
   engine. Dynamic topology still needs a common-dimension directory rule.

## Budget and recovery

Each checker/build is capped at 60 seconds; use finite explicit history bounds
before any larger exploration. Save source and command before an expanded run.
No timing claim is planned until correctness/cost questions justify it. If
execution stops, retain partial logs; a timeout is not a mathematical verdict.
Root is the only Git/Issue writer. Public Git fetch works; direct Git push lacks
credentials in this environment. Checkpoints are created through the connected
GitHub tree/commit/ref API, with an expected-head check, then fetched into this
checkout. Never record an unpushed local commit as a remote recovery point.
