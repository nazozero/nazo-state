# Recovery entry

Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Branch: `research/issue-25-local-residual-publication`.
Tracking Issue: https://github.com/nazozero/nazo-state/issues/25

## Current checkpoint

Checkpoint 3 preparation. Initial hypotheses were pushed as
`c12c05d3e2414a8648c7321948ea97bf7018dacf`. The inherited small controls passed:
32,766 edge subsets, 119 prefixes, both publication-gap negatives, and two Rust
tree tests. The separate direct-array history oracle and its controls are
ready. Checkpoint 2 was pushed as `d8ecf95ec6dc5be7dfb0654ce3f6dcb51db38606`.
The new `theory/THEORY.md` proves the scoped SC construction, including maximum
generation dominance and boundary settlement. The first Rust source passes
seven targeted tests. The independent initial finite explorer exhausted its
selected cases: 60,422 memoized states, 7,263 positive abstract histories, six
negative variants with explicit traces. These are finite evidence, not an
unbounded model-checking claim.

## Next executable actions

1. Run the expanded independent finite SC explorer:
   `python3 research/local-residual-publication/checker/explore_sc.py --out /tmp/issue25-sc.json`.
   It now includes Boundary/Settled cases and an explicit 250,000-state cap per case. This
   is bounded verification, not an exhaustive unbounded concurrent proof.
2. Run the frozen boundary algebra sweep, at most 60 seconds:
   `timeout 60s python3 research/local-residual-publication/checker/algebra_sweep.py --out /tmp/issue25-algebra.json`.
   Explicit scope: n=3..9, depth 3 endpoint-pair sequences, both path orders;
   verify direct-array labels at every write, local phase-demand bounds, and
   at most two cleanup edges with zero quiescent phase demand.
3. Generate actual Rust event histories and check them through the independent
   direct-array oracle. Refined packed state is
   base16/delta16/generation32; nonzero delta distinguishes an installed term,
   while cleanup retains g and sets delta zero. Equal-label swaps do not
   install. Validate exact full words; never wrap g.
4. New next hypothesis, not yet accepted: put the commit witness in the last
   installed path edge (a locally named anchor), replacing the shared C word.
   First freeze an exact packing/generation/discovery proof; do not silently
   transfer the C-based theorem to this new publication point.
5. Explore the observer/writer cost tradeoff, then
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
