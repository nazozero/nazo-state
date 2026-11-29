# Recovery entry

Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Branch: `research/issue-25-local-residual-publication`.
Tracking Issue: https://github.com/nazozero/nazo-state/issues/25

## Current checkpoint

Checkpoint 2 preparation. Initial hypotheses were pushed as
`c12c05d3e2414a8648c7321948ea97bf7018dacf`. The inherited small controls passed:
32,766 edge subsets, 119 prefixes, both publication-gap negatives, and two Rust
tree tests. The separate direct-array history oracle and its controls are
ready. New publication proofs and Rust code remain in progress.

## Next executable actions

1. Run the now-frozen independent finite SC explorer:
   `python3 research/local-residual-publication/checker/explore_sc.py --out /tmp/issue25-sc.json`.
   It has 15 selected cases and an explicit 250,000-state cap per case. This
   is bounded verification, not an exhaustive unbounded concurrent proof.
2. Complete the lifted-symbol and coherent-reader proof, including a new
   serial-generation dominance lemma. If G is the maximum observed generation,
   every lower generation is committed; only the XOR coefficient at G can
   require the one committed-generation word C.
3. Implement safe Rust 1.100.0 scalar prototype. Refined packed state is
   base16/delta16/generation32; nonzero delta distinguishes an installed term,
   while cleanup retains g and sets delta zero. Equal-label swaps do not
   install. Validate exact full words; never wrap g.
4. Explore H3 lazy absorption and its observer/writer cost tradeoff, then
   bounded multiwriter, batch, dynamic membership and native value gates.

## Budget and recovery

Each initial checker/build is capped at 60 seconds; use finite explicit
history bounds before any larger exploration. Save source and command before
an expanded run. No timing claim is planned until correctness/cost questions
justify it. If execution stops, keep partial logs and commands; do not turn
a timeout into a mathematical verdict. Root is the only Git/Issue writer.
Public Git fetch works; direct Git push lacks credentials in this environment.
Checkpoints are instead created through the connected GitHub tree/commit/ref
API, with an expected-head check, then fetched into this checkout. Never record
the unpushed initial local commit as a remote recovery point.
