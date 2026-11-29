# Fixed sparse decoder verification plan

Publish the Rust source and independent Python oracle before the finite batch.
The source implements component contraction and two integer minimum cuts;
the oracle enumerates every q directly and imports no graph algorithm.

- Exhaust all absent/forbidden/allowed choices for H=1..4, both target edge
  types up to hint-row permutation: **39,871 cases** with unit probe costs.
- Add **864 deterministic weighted/parallel-column cases**, H=1..12, including
  zero-cost cells and forbidden copies of the target column.
- Compare infeasibility, optimum cost, the actual returned decoder, and full
  basis coefficients. No original H=5 encoding solver is called.
- Save compact source/input/output hashes, exact counts and representative
  witnesses. The input batch is reproducible and is not duplicated in Git.
- No hardware timings are taken. This is validation of a finite construction,
  not evidence of a faster complete engine or an optimal unknown encoding G.

Actual compiler path in this session:
`/workspace/scratch/d692b3b2d8c8/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin/rustc`
(read-only; verified official Rust1.100.0 / LLVM23.1.5).

Portable commands, after selecting the exact toolchain in a fresh environment:

```sh
rustc +1.100.0 --edition=2024 -D warnings -C opt-level=2 \
  research/cross-track-audit/complexity/graphic_decoder.rs -o /tmp/graphic-decoder
python research/cross-track-audit/complexity/verify_graphic_decoder.py \
  /tmp/graphic-decoder /tmp/graphic-decoder-checks.json
```

The first command uses a rustup shim. Calling the absolute rustc binary directly
omits `+1.100.0`. Compilation with that direct path succeeded before the source
freeze; no finite batch has run at this preparation checkpoint. If interrupted,
rerun only this deterministic finite checker, never the original benchmark.
