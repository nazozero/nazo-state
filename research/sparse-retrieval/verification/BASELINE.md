# Independent acceptance interface and bounded parent reproduction

Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Task: Issue #27. No live #19/#22/#23/#24 state, source, branch or solver was used.

## Result

The new `acceptance.py` independently checks a fixed binary encoder in three
ways: complete enumeration of every hint coefficient vector; exact adaptive
decision-tree optimization over all independent raw inputs; and explicit
coefficient/value reconstruction of every returned witness. Its decision-tree
implementation partitions tuples of possible inputs. It imports neither a
candidate encoder nor the parent's graph/min-cut code.

For the parent reproduction only, the frozen Rust min-cut executable is a
third comparator. The tested domain contains all nonzero target columns of
weight at most two, all nontarget columns including zero and repeats, all
forbidden sets, and both unit and deterministic nonuniform costs including
zero. Enumerated ranges are `H=1,2; L=1..3` and `H=3; L=1..2`.

**660 cases passed: 524 feasible, 136 infeasible.** Every optimum agrees among
the independent q oracle, exact adaptive decision tree and frozen min-cut.
The frozen program's returned q is expanded independently, so equal numeric
costs alone are insufficient for acceptance.

Five discriminating controls additionally establish:

1. A zero target is unrecoverable on the full independent input domain.
2. A forbidden parallel column prevents recovery.
3. An allowed parallel raw is charged; hint cost 1 plus raw cost 4 gives 5.
4. The promise `x0=x1` makes a zero-column target recoverable at cost 1,
   demonstrating why independent-input optimality does not extend to promises.
5. A deliberately omitted paid raw cell is rejected as a corrupt certificate.

An ungrounded weighted example additionally exercises orientation choice.
The finite checks support the parent's stated theorem; they do not extend its
scope to dynamic encodings, constrained raw states, hidden transcripts,
expected randomized cost or complete engines.

## Reproduction

From the repository root, with exact Rust **1.100.0**, **Edition 2024**:

```sh
rustc +1.100.0 --edition=2024 -D warnings -C opt-level=2 \
  research/cross-track-audit/complexity/graphic_decoder.rs \
  -o /tmp/nazo27-graphic-decoder
python3 research/sparse-retrieval/verification/acceptance.py \
  --rust /tmp/nazo27-graphic-decoder \
  --out /tmp/nazo27-baseline-receipt.json
```

The executing compiler reported `rustc 1.100.0 (0ef1bc386 2026-11-09)`,
host `x86_64-unknown-linux-gnu`, LLVM `23.1.5`. In this environment the shim is
`/home/agent/.cargo/bin/rustc`. No performance timings were collected.
`baseline-receipt.json` retains source hashes, a deterministic complete
case/witness-stream hash, input/output hashes and controls rather than a large
duplicated case file. The source fully regenerates the cases.

## New-candidate interface

Supply a JSON array to `--cases FILE`:

```json
[
  {"name":"parallel-paid","hints":1,"columns":[1,1],"target":0,
   "forbidden":[],"hint_costs":[1],"raw_costs":[1,4]}
]
```

`columns[t]` is a bitmask of the rows containing raw coordinate `t`. The
target raw is always unavailable. Every other raw not in `forbidden` is
available. Costs default to one. The result retains the selected q, actual
hint/raw supports and exact adaptive optimum for every supplied case.

The q oracle handles general binary columns, including weight greater than
two. The optional Rust comparison is automatically restricted to its stated
graphic interface; the receipt states the exact number compared. The finite
adaptive acceptance domain is deliberately capped at eight independent raw
bits; the q domain at sixteen hint bits. Exceeding a cap fails explicitly.

`exact_truth_tree` also accepts arbitrary fixed finite cell truth tables,
including nonlinear ones and nonbinary outcomes. It still optimizes exact
deterministic worst-case queries over its declared domain. This reusable
mathematical oracle does not imply that any such table has an efficient
construction, update rule or compact physical representation.

## Review sources

Read and compared the frozen `complexity/GRAPHIC_DECODER.md`,
`complexity/graphic_decoder.rs`, `complexity/verify_graphic_decoder.py`,
`encoding/verify_adaptive_decoder.py`, `encoding/GRAPHIC_DECODER_REVIEW.md`,
and section 5 of `lifecycle/CROSS_PROOF_REVIEW.md`. Their hashes are bound in
the receipt. The known dense-implementation complexity correction is preserved;
this work makes no new min-cut runtime claim.
