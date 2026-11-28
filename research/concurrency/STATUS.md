# Recovery status

## Fixed context

- Issue: <https://github.com/nazozero/nazo-state/issues/2>
- Branch: `research/concurrency-transactions-20261129`
- Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`
- Toolchain: Rust `1.100.0 (0ef1bc386 2026-11-09)`, LLVM 23.1.5.
- Main must not be merged without independent review.
- First-round external parallel candidate outputs have not been read.

## Checkpoint 1: independent findings and executable kernel

Checkpoint 0 is published as `f44b7effd762804c10d841fc4be78a4e438c83f1`.
The baseline all-feature suite passed on Rust 1.100.0: 43 runtime tests plus
two documentation tests; three ignored tests are subprocess entry points invoked
by the crash-test parents.

Independent [source audit](baseline-audit.md) and [theory study](theory.md) are
complete. The source audit found no established baseline defect. The central
generic-API constraints are once-only mutation callbacks and owned old-value
return while read callbacks borrow arbitrary native values. These constraints
rule out transparent callback retries and immediate ownership transfer while
old borrowers remain alive.

The restricted [kernel](kernel/src/lib.rs) has sequentially consistent and
Acquire/Release variants plus an equal-cell-layout `RwLock` control. Four native
tests pass: contended pair invariants for both orderings, rollback/duplicate/
generation exhaustion, and callback cardinality/input order. No performance run
has yet been accepted. The Acquire/Release variant remains a research candidate,
not a generally proven replacement. Independent review and finite models are
in progress.

No performance conclusion, originality claim, or production-code change exists.

## Next concrete actions

1. Complete the kernel proof/review and weak-memory model bridge.
2. Finish pinned Papaya/scc/reclamation-source comparison.
3. Publish all model outcomes, including failed falsification attempts.
4. Run the predeclared short, repeated experiment matrix after correctness gates.
5. Independently review measurements and create linked issues for unresolved
   ownership/reclamation and dependency-scoped durability problems.

## Local execution context

The checkout used to initialize this study is
`/workspace/scratch/94e00fda01e3/nazo-state`. Toolchain binaries are under
`/workspace/scratch/f24e11454917/toolchain/cargo/bin`, with matching `CARGO_HOME`
and `RUSTUP_HOME` under that `toolchain` directory. These paths are conveniences,
not prerequisites: a new machine should install Rust 1.100.0 using rustup.

Baseline commands:

```sh
cargo +1.100.0 test --no-default-features --locked
cargo +1.100.0 test --all-features --locked
```
