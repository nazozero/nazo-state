# Recovery entry

Parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Branch: `research/issue-25-local-residual-publication`.
Tracking Issue: https://github.com/nazozero/nazo-state/issues/25

## Current checkpoint

Checkpoint 5 preparation. Initial hypotheses were pushed as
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
Its independent SC source was frozen as C4,
`44e25bcb3f812abaf089777453fa221fd8bc2cd0`, before its stronger run.
That run passed: 54,828 anchor SC states / 9,536 positive abstract histories;
anchor-first and omitted-validation variants yield rejected histories.
The actual counter Rust harness produced 1,200 histories (including 48 real
threaded cases), all accepted by the separate array specification.

## Next executable actions

1. Run the complete portable verification with the newly frozen harnesses:
   `python3 research/local-residual-publication/verify.py --out /tmp/issue25-verification --models`.
   Each subprocess is capped at 60 seconds; explicit state caps remain in the
   model sources. The runner saves its command/source/toolchain manifest and
   partial evidence on failure. Actual history raw data and binaries stay in
   that scratch output; only compact receipts and selected witnesses are kept.
2. Actual Rust event histories are checked through the independent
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
4. `theory/BATCH.md` now derives prepared multi-state anchor publication and
   the restricted optimum `|H|+|R|-nu(H[R])-1`. Its independent finite script
   is frozen before execution. It is not a Rust batch implementation.
   `checker/multiwriter_sc.py` is also frozen before execution: fixed prepared
   disjoint owners on n4 and n9, including two external anchors at one query;
   no dynamic admission or multiwriter Rust claim. Preserve the vector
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
