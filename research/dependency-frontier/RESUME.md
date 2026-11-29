# Recovery entry

Start at Issue #29's exact latest SHA, not a moving branch name. Read
`CONTRACT.md`, `JOURNAL.md`, and each subdirectory's plan/proof before running.

Parent is `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Branch is `research/dependency-frontier-20261129`.
Only `research/dependency-frontier/` is writable for this task.

## Current CP3 recovery — second and third Rust acceptance pending

Read `certificates/THRESHOLDS.md`, `PAIR_CLOCK_PLAN.md`,
`certificates/FROZEN_CUTS.md`, and the source-audit limitations. Both new Rust
sources compiled with -D warnings and passed targeted unit tests. Run the frozen
external comparison after compiling `frozen_cuts.rs` and `pair_clock.rs`:

```bash
timeout 60 python3 check_refinements.py --frozen PATH_TO_FROZEN_BINARY \
  --pair PATH_TO_PAIR_BINARY --max-n 8 --out refinement-checks.json
```

If successful, record structural counts for long-tail and alternating families,
then finish the exact compiler/source manifest, recovery runbook and report.
Do not turn the pair stamp into a physical durability or general raw-certificate
validation claim. Unknown old dependencies and sparse recovery continuation
remain explicit next research problems.

## CP1 — mathematical construction and prototype acceptance pending

**Superseded by CP2 acceptance:** `prototype-checks.json` records the successful
full Rust/oracle comparison through n=8. Original sources and review bindings
are unchanged. Next investigate `FROZEN_PROTOTYPE_PLAN.md`: implement a second
separate prototype using canonical Prefix/FrozenCuts and rows/runs, then compare
against the same explicit relation oracle. Do not call the new construction
accepted until its independent checks have completed. Math theorem 8 records
the newly proved once-only event reassignment bound.

Completed: read `math/RESULTS.md` for the sharp finite-horizon theorem,
`sources/INDEPENDENT_RECOURSE_REVIEW.md` for independent minimax evidence,
and `certificates/THEORY.md` for stable interpretation and recovery scope.
The first Rust source is `frontier.rs`; the frozen plan is
`PROTOTYPE_PLAN.md`. It compiled on exact Rust 1.100.0 and passed its two
unit tests. Full finite Rust comparison has not yet run at this checkpoint.

Next executable action (60-second initial budget): compile `frontier.rs` with
`rustc --edition=2024 -D warnings -C opt-level=2`, then run
`python3 check_prototype.py --binary PATH --max-n 8 --out prototype-checks.json`.
Investigate any mismatch before revising claims. Retain the source and failed
trace if a failure occurs. Then study depth reduction and independent durable
publication requirements without pretending the node bound is total runtime.

## Original CP0 hypotheses

The fixed four-event width-two adversary and one-reassignment positive
control are the first acceptance targets. Current parallel hypotheses:

- A fixed explicit recoloring budget cannot maintain exactly two named chains
  for arbitrary-length up-growing width-two input.
- The mutable dependency interface is smaller than total history: connected
  incomparability components may seal permanently, permitting persistent
  chain expressions and stable-handle certificates.
- A sealed historical ideal admits query-relative portal signatures; arbitrary
  future references to its interior are a necessary negative control.

These are hypotheses at CP0, not accepted conclusions. Next: reproduce the
parent's smallest control, independently verify a parameterized adversary,
and write precise symbolic update invariants before prototype implementation.

Exact compiler is available through rustup or a direct Rust 1.100.0 binary;
verify `rustc -Vv` before use. Do not borrow tools from other research workspaces.
Temporary binaries/results go in an external scratch directory. Evidence
source and compact JSON receipts stay here. No hardware speed claim is planned.
