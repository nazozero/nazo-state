# Recovery entry

Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Branch: `research/issue-25-local-residual-publication`.
Tracking Issue: https://github.com/nazozero/nazo-state/issues/25

## Current checkpoint

Initial hypothesis checkpoint. No new positive theorem or prototype result is
accepted yet. Read `CONTRACT.md` and `HYPOTHESES.md` first. All parent evidence
is frozen. Rust 1.100.0 is installed and its verbose identity has been checked.

## Next executable actions

1. Reproduce only the inherited path-boundary controls and small Rust tree
   tests; preserve receipts under `results/parent-controls/`.
2. Derive the full lifted-symbol invariant and coherent-reader proof for H1,
   then the monotone-publication-word / retained-generation refinement H2.
3. Write a safe scalar Rust prototype and a separately implemented Python
   history oracle. Both write orderings need positive controls.
4. Explore H3 lazy absorption and its observer/writer cost tradeoff, then
   bounded multiwriter, batch, dynamic membership and native value gates.

## Budget and recovery

Each initial checker/build is capped at 60 seconds; use finite explicit
history bounds before any larger exploration. Save source and command before
an expanded run. No timing claim is planned until correctness/cost questions
justify it. If execution stops, keep partial logs and commands; do not turn
a timeout into a mathematical verdict. Root is the only Git/Issue writer.
