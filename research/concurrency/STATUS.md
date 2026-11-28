# Recovery status

## Fixed context

- Issue: <https://github.com/nazozero/nazo-state/issues/2>
- Branch: `research/concurrency-transactions-20261129`
- Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`
- Toolchain: Rust `1.100.0 (0ef1bc386 2026-11-09)`, LLVM 23.1.5.
- Main must not be merged without independent review.
- First-round external parallel candidate outputs have not been read.

## Checkpoint 3: first hardware matrix and targeted follow-up

Checkpoint 0 is `f44b7effd762804c10d841fc4be78a4e438c83f1`;
checkpoint 1 is `5d528e253c2dadcbf8b9e0cce5af437ea788c868`.
Checkpoint 2 is `76764af88a0266097c6f69be996580025c3b6fdf`; both research
verification jobs and the existing CI passed. Draft PR: <https://github.com/nazozero/nazo-state/pull/9>.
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
generation exhaustion, and callback cardinality/input order. Two additional
history-checker tests now pass (200 overlapping SC histories and a known-bad
history). Kernel Clippy with `-D warnings` passes.

**Acquire/Release is rejected.** The independent [kernel review](kernel-review.md)
found an IRIW execution with two independent writers and opposite accepted
reader snapshots. [Models](models/README.md) preserve the concrete axiomatic
witness and the unsuccessful capped Loom search. Initial pair/conservation
models passed but did not establish a global serialization order. The SC
reference has an explicit restricted linearizability argument; bounded models
are supplemental, not the proof.

The [reference-source report](reference-source.md) traces pinned Papaya/Seize,
scc/sdd/saa and parking_lot implementations. [Measurement review](measurement-review.md)
approved restricted screening after fixing the common timing window and resetting
measured RNG state. AR is excluded from the measurement CLI. Read/write sampled
p99 and sample counts are separated; the maximum is labeled sampled. The callback
non-reentry restriction is documented.

[Matrix 1](results/matrix-1/README.md) completed all 216 processes with no invariant
failure. Essential aggregates and environment metadata total about 42.5 kB.
The read-side mechanism shows a strong screening signal, but contended runs
vary substantially and the two-lock control may pay a convoy cost for fixed
pairs. No huge hot-pair ratio is accepted as a general superiority claim.

Independent review also identified the practical 31-bit-generation budget. A
separate SC stamp/payload control now provides 63 nonwrapping generation bits;
it adds payload loads/stores and still has no generic lifetime solution.
Its four tests and the existing six kernel/history tests pass, Clippy passes,
and independent SC proof review found no blocker. Pair-specialized Mutex/RwLock
controls use one lock per pair and the same total padded storage.

Linked independent follow-ups: [owned-value lifetime coordination #6](https://github.com/nazozero/nazo-state/issues/6)
and [dependency-scoped durable publication #7](https://github.com/nazozero/nazo-state/issues/7).

No full-engine performance conclusion, originality claim, or production-code
change exists. [Claim review](claim-review.md) additionally requires durable
dependency evidence to be stable before **publication**, not only acknowledgment.

## Next concrete actions

1. Run the frozen targeted matrix: packed SC, split SC, per-cell RwLock,
   pair RwLock and pair Mutex; hot pair read, 95% read, pure write, and disjoint
   pair write; 1/8 workers; three repeats; 200 ms warmup + 2 s measurement.
   This is 120 processes. No competing local CPU experiments.
2. Summarize medians/ranges and inspect writer-tail/fairness regressions. Preserve
   tiny sample counts and broad run ranges; do not claim stable tail estimates.
3. Independently review the results; publish a stage conclusion with supported,
   rejected and unresolved claims. Main remains untouched.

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
