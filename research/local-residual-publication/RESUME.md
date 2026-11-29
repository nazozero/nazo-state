# Recovery entry

Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Branch: `research/issue-25-local-residual-publication`.
Tracking Issue: https://github.com/nazozero/nazo-state/issues/25

## Current checkpoint

Checkpoint 4 preparation. Initial hypotheses were pushed as
`c12c05d3e2414a8648c7321948ea97bf7018dacf`. The inherited small controls passed:
32,766 edge subsets, 119 prefixes, both publication-gap negatives, and two Rust
tree tests. The separate direct-array history oracle and its controls are
ready. Checkpoint 2 was pushed as `d8ecf95ec6dc5be7dfb0654ce3f6dcb51db38606`.
The new `theory/THEORY.md` proves the scoped SC construction, including maximum
generation dominance and boundary settlement. The first Rust source passes
seven targeted tests. The independent initial finite explorer exhausted its
selected cases: 60,422 memoized states, 7,263 positive abstract histories, six
negative variants with explicit traces. These are finite evidence, not an
unbounded model-checking claim. C3 was pushed as
`e8027acc431cba2ae07bafabdabc1768db010dba`.

Boundary verification is complete: 161,163 finite SC states / 17,927 positive
abstract histories and all six negative mutations; the independent depth-three
sweep checks 170,994 repairs and 8,752,136 labels for n=3..9, both orders, with
zero quiescent publication demand. The separate last-edge anchor construction
is now specified and implemented in `theory/ANCHOR.md` and
`prototype/src/anchor.rs`; all ten crate tests and warning-free Clippy pass.
Its independent SC source is frozen before the stronger run below.

## Next executable actions

1. Run the newly frozen anchor SC checker, at most 60 seconds:
   `timeout 60s python3 research/local-residual-publication/checker/explore_anchor.py --out /tmp/issue25-sc-anchor.json`.
   Explicit 250,000-state cap per case; positive local/nonlocal discovery,
   continuous repairs and paused reads; negative early-anchor/no-validation.
2. Generate actual Rust event histories and check them through the independent
   direct-array oracle. Refined packed state is
   base16/delta16/generation32; nonzero delta distinguishes an installed term,
   while cleanup retains g and sets delta zero. Equal-label swaps do not
   install. Validate exact full words; never wrap g.
   Run `cargo +1.100.0 run --offline --release -- histories` from `prototype/`,
   save stdout in scratch, and pass it to `checker/verify_histories.py` with
   `--summary-only`. Use `costs` for operation counts, not timing.
3. The anchor packs base16/delta16/generation16/edgeID16 into one real atomic
   word, trading generation horizon for local discovery. It has no shared C:
   the last data-edge install commits, followed by at most one settlement.
   Check this independently before accepting that stronger result.
4. Investigate prepared multi-state residual covers and a fixed-ownership
   multiwriter model separately from dynamic admission; preserve the vector
   snapshot counterexample across independent writer phases.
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
