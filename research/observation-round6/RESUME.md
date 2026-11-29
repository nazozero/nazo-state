# Recovery checkpoint R1: semantics corrected, complete controls frozen

R1a launcher correction: R1 `81c3335db42287880aedf10ca2daa792a4142ed7`
passed correctness gates. Its first launcher invocation stopped before creating
a campaign or running a benchmark: unfiltered Cargo metadata tried to fetch an
uncached dependency for another target despite an offline host build succeeding.
The launcher now filters metadata to the actual rustc host. No Rust measured
implementation changed and no timing rows were discarded. Use the R1a commit
containing this note as the exact measurement source.

Parent Q5: `b2d44bb17dd83dab6396c24504306b1cb71eec11`.
R0: `aa5a15cff50721c072dae3f727d5c1be58e82062`.
Branch: `research/34-observation-round6`; main unchanged.

## Governing objective

The user explicitly changed the priority during this round: lowest necessary
computation and strongest actual performance, not mandatory novelty. Read
`theory/SEMANTICS_AND_COST.md` first. Ordinary non-Clone native values may move
between exclusive operations. Inline HashMap/Swiss are primary controls;
stable-address storage is a separately labelled semantic tier.

## Completed at R1

- Minimal exact sequential colored-address map, 192-byte tiles, arbitrary keys,
  full-hash collisions, stable non-Clone native values, deletes, grow and shrink.
- Four same-layout modes: address route, explicit route, native hash route,
  and a genuinely single-free-list uniform allocator with native hash route.
- Six mature/direct controls including inline HashMap/Swiss, boxed lean/matched
  Swiss and inline/boxed production Baseline. No production code changed.
- 14 Rust tests plus strict all-target Clippy/fmt passed. Cross-review corrected
  panic cleanup, removed runtime division, and removed an unnecessary color
  free-list scan from the uniform control before measurement.
- Scoped observation/transition proofs and F expiry transport law preserved,
  with collision, history retention, finite-window, pollution and ABA limits.
- Independent finite semantic oracles have source/binary receipts. These are
  not performance measurements or proof of a concurrent native container.

## Next action

Run the committed source-bound `measurement/plan.json` serially: 10 controls,
10 balanced rounds, u64 n=256/16,384/262,144. Full construction, reads, at least
two complete live-set churns, natural growth, two reserve events and shrink are
included. Do not rerun parent campaigns. Then run separate COUNT=true census
with the same u64 keys and capacity schedule. Preserve all aggregate runs.
Do not develop this candidate further if direct controls settle the decision.
No benchmark has been run at R1; source and result checkpoints must be distinct.

## Reproduction

```
python3 research/observation-round6/measurement/runner.py --source EXACT_R1_COMMIT --plan research/observation-round6/measurement/plan.json --name c1-minimum-cost --cpu 0 --target native
```

Use the source commit holding this file. Compiler is Rust 1.100.0, Edition2024.
All timings are exploratory shared-guest wall time, not PMU or service tails.
Native slab memory is retained at its historical high-water mark; shrink only
shrinks the directory. Raw slab bytes exclude allocator headers/bookkeeping.
No main merge or authorization to replace the production engine is implied.
