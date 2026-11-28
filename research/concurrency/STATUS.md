# Recovery status

## Fixed context

- Issue: <https://github.com/nazozero/nazo-state/issues/2>
- Branch: `research/concurrency-transactions-20261129`
- Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`
- Toolchain: Rust `1.100.0 (0ef1bc386 2026-11-09)`, LLVM 23.1.5.
- Main must not be merged without independent review.
- First-round external parallel candidate outputs have not been read.

## Checkpoint 0: initialized

Repository and branch exist. Initial hypotheses and acceptance gates are frozen
in README. Rust 1.100.0 is installed and its exact version verified. The baseline
uses `parking_lot` shard read/write locks and caller-driven synchronous group
commit. Source audit and independent prior-art study are in progress.

No performance conclusion, originality claim, or production-code change exists.

## Next concrete actions

1. Run the baseline correctness suite with Rust 1.100.0.
2. Finish source cost inventory and prior-art matrix.
3. Implement the restricted packed-cell kernel and a matching lock baseline.
4. Check positive and intentionally broken models; preserve smallest traces.
5. Run short, repeated experiments on recorded hardware after correctness gates.
6. Independently review evidence, limitations and proposed next research stage.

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
