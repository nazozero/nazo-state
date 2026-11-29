# Recovery entry

Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Branch: `research/issue-25-local-residual-publication`.
Tracking Issue: https://github.com/nazozero/nazo-state/issues/25

## Current checkpoint

Checkpoint 8 preparation: C6 replacement acceptance completed all 17 commands
from a clean source checkpoint. All 1,424 actual Rust histories passed the
independent array oracle (including 80 actual threaded histories). The observable
model checked 13,552 request prefixes and 260,678 scalar answers; all visible
quiescent queries are local. Twelve tests, Clippy and formatting passed. Exact
receipts and old/new oracle reference controls are saved in `results/`.

The stronger replacement-only local-seal construction now has a parameterized
proof, independent source review and a dedicated Rust module plus history harness.
It infers the relevant phase from observable support and a local final-edge bit;
no remote phase read or anchor address remains. Dedicated finite checkers are
frozen alongside it before execution. It has not yet passed prototype acceptance
at this checkpoint. Six new tests are source-inspected, not yet reported passed.
`HYPOTHESIS_SEAL.md` preserves the earlier discovery/recovery point.

Published recovery history:

| Checkpoint | Commit | Scope |
|---|---|---|
| C1 | `c12c05d3e2414a8648c7321948ea97bf7018dacf` | Frozen isolated hypotheses |
| C2 | `d8ecf95ec6dc5be7dfb0654ce3f6dcb51db38606` | Parent controls, independent history oracle |
| C3 | `e8027acc431cba2ae07bafabdabc1768db010dba` | SC residual theory and first Rust |
| C4 | `44e25bcb3f812abaf089777453fa221fd8bc2cd0` | Boundary evidence; anchor source frozen |
| C5 | `b77046b589a97f2d6d25d206fdb6044bfe5232a7` | Anchor evidence; batch and colored models frozen |
| C6 | `4b73c51bee0afc3814e1ccd09a294ef6521e39a4` | Batch/colored evidence; observable replacement source frozen |
| C7 | `35883b216a5143bc8a04cea11f81552a5b946688` | Observable replacement accepted; seal hypothesis and lifetime information |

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

1. Run the newly frozen focused acceptance:
   `python3 research/local-residual-publication/verify.py --out /tmp/issue25-seal-verification --focus-seal`.
   It checks formatting, all Rust tests/lints, the new actual history harness,
   its direct-array verdict and operation counts, and focused local-seal,
   plane-algebra and lease-polynomial controls. Preserve existing general
   anchor behavior; the new type forbids root queries, swaps, cleanup and abort.
   The explicit finite budgets are in the source; every command has a 60s cap.
2. Validate the new source with the exact toolchain and independent array oracle.
   Reuse existing accepted receipts where the code/specification did not change;
   broaden checking only for a concrete new risk. Save a source-bound manifest.
3. Review the fixed-owner direct-sum encoding as a separate multiwriter theorem,
   with every plane, owner lookup and sparse-addressing cost charged. A hidden
   root observation can be invalid when independent phases are sampled.
4. Review the native-lifetime indistinguishability argument and finite-budget
   polynomial representation as mathematics, not an implemented reclamation
   algorithm. An unannounced native borrow is absent from the scalar edge state.
5. Keep overlap/admission, generation reuse, dynamic topology, panic staging and
   stable-log-before-publication as explicit next obligations. No mature engine
   or hardware speed claim is admitted by the scalar results.

## Budget and recovery

Each checker/build is capped at 60 seconds; use finite explicit history bounds
before any larger exploration. Save source and command before an expanded run.
No timing claim is planned until correctness/cost questions justify it. If
execution stops, retain partial logs; a timeout is not a mathematical verdict.
Root is the only Git/Issue writer. Public Git fetch works; direct Git push lacks
credentials in this environment. Checkpoints are created through the connected
GitHub tree/commit/ref API, with an expected-head check, then fetched into this
checkout. Never record an unpushed local commit as a remote recovery point.
