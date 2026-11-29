# Encoding/algebra audit: recovery and exact scope

Parent research: Issue #21, branch `research/cross-track-audit-20261129`.
This folder owns only the independent #3/#16/#18 sub-audit and its cross-track
derivations. The parent owns commits, push, Issue bodies, and integration.

## Read first

1. `AUDIT.md`: scientific assessment, complete proof chains, source/measurement
   limits, hidden assumptions, and ranked stage-appropriate next questions.
2. `RESULT_LEDGER.csv`: machine-readable established/refuted/unresolved claims.
3. `input-manifest.json`: exact frozen Git SHAs, source hashes, and **coverage
   levels**. A whole proof read, a targeted source read, an independent new
   computation, and a same-source replay are deliberately different categories.
4. New results: `PERMUTATION_TWO_PROBE.md`, `EXCHANGE_TREES.md`, and
   `GRAPHIC_DECODER_REVIEW.md`.
5. Concurrency cross-review: `../lifecycle/PATH_BOUNDARY_CERTIFICATES.md` and
   `../lifecycle/CROSS_PROOF_REVIEW.md`. Neither sequential tree prototype is
   itself a concurrent publication algorithm.

## Immutable evidence roots

| Issue | Git SHA | Subtree |
|---|---|---|
| #3 | `5fc11dd75f7d51daad150d85bee7c238cb87e671` | `research/data-layout` |
| #16 | `01e9e2854fe21bc0289307db580907ab8b51921b` | `research/round2-math-foundations` |
| #18 | `ab9326a93272ba72ffbbf5184d9ee17a2ba768be` | `research/number-theory-algebra` |

The local frozen root used for all executions was
`/workspace/scratch/b380895b962a/frozen`.
Recreate those read-only paths from the commits if the workspace is unavailable.
Do not resolve mutable branch heads, edit original Issues, or inspect/modify a
live #19 session. The #19 relation uses the parent's fixed unfinished snapshot
only and does not certify its global negative claim.

## What each executable checks

| Source | Preserved output | Evidence type |
|---|---|---|
| `verify_frozen.py` | `frozen-verification.json` | New independent K4 closure, rank geometry, F17 interpolation, raw #3 arithmetic, all #18 value digests/aggregates |
| `verify_anchor_witnesses.py` | `anchor-verification.json` | New independent complete closure/identity checks of both #16 positive SAT anchors |
| `replay_certificates.py` | `certificate-replay.json` | Nine original std-only Rust certificate replays plus newly written RUP reason verifier |
| `verify_encoding.py` | `verification.json` | New finite row-set/repair enumeration and independent tree algebra |
| `tree_locator.rs` | `tree-locator-results.json`, `tree-locator-tests.txt` | Safe Rust fixed-member tree construction, final swap/undo correctness and symbol/probe counts |
| `ordered_tree_locator.rs` | `ordered-tree-results.json` | Separate safe Rust single-prefix construction and every prefix's exact residual; old schedule as negative control |
| `verify_adaptive_decoder.py` | `adaptive-decoder-verification.json` | Independent exact decision-tree optimum versus q enumeration; no minimum-cut implementation shared |

All finite checkers support the written proofs rather than turn bounded
enumeration into an arbitrary-size theorem. No timings from these checks are
scientific performance results.

## Two tree schedules: retain both

Both prototypes store the same `n-1` XOR edge symbols and use the same fixed
degree-three tree. Both perform `d=distance(s,t)` changed-symbol RMWs and at most
six pre-swap label probes. Those label probes exclude the RMW reads. The fixed
sum is a compile-time const parameter; a changing sum would need new accounting.
The Vec header, allocation, and allocator overhead are real costs.

| Property | Original `tree_locator.rs` | Separate ordered prototype |
|---|---|---|
| Write order | Larger-index frontier climbs from either end | Discover both ancestor paths, then write one contiguous path prefix |
| Scratch | Constant number of scalar indices/words | Two temporary `Vec<usize>` paths |
| Initialized path indices | No path buffer | Exactly `d+2`, including two copies of LCA |
| Temporary capacity | No path allocation | Actual capacities reported; `O(log n)` on this tree |
| Residual boundary | At most four vertices | At most two vertices |
| Residual-only tuple | `(s,t,a,b,delta)` | `(s,frontier,delta)` |
| Concurrent evidence binding | Unproved | Unproved |

For the original schedule, selected edges equal
`path(s,a) XOR path(t,b)`, so their boundary is
`e_s+e_a+e_t+e_b`; repeated endpoints cancel. The smallest four-boundary state
is `n=5`, swap `(2,4)`, after writing child edges 4 then 2. With labels
`[1,2,4,8,15]`, the intermediate labels are `[10,9,15,8,4]`.
This refutes **two** boundary vertices for that schedule, not constant support.

For the ordered schedule, each completed store has boundary `e_s+e_frontier`.
It pays `d` parent steps before writing, two Vec headers (48 bytes on the
executed target), and their allocations. For `n<=8`, at most six initialized
indices and eight allocated indices occur in the saved finite run. Validation
callbacks read all vertices and are checker overhead, not a proposed production
query path. They do not make the multiword update atomically visible.

The old source and old receipt have **not** been overwritten. New source,
binary, output, compiler identity, and actual argv are in
`ordered-construction-manifest.json`; the former evidence remains bound by
`construction-manifest.json`.

## Reproduction

Run from the repository root. The commands below are recovery commands; exact
commands originally executed are preserved in the manifests. These commands
write separate replay outputs so the accepted receipts are not silently replaced.

```sh
NAZO_FROZEN=/workspace/scratch/b380895b962a/frozen
NAZO_RUSTC=/workspace/scratch/d692b3b2d8c8/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin/rustc
mkdir -p research/cross-track-audit/encoding/.replay
"$NAZO_RUSTC" -Vv
python research/cross-track-audit/encoding/verify_frozen.py "$NAZO_FROZEN" > research/cross-track-audit/encoding/.replay/frozen-verification.json
python research/cross-track-audit/encoding/verify_anchor_witnesses.py "$NAZO_FROZEN" > research/cross-track-audit/encoding/.replay/anchor-verification.json
python research/cross-track-audit/encoding/replay_certificates.py "$NAZO_FROZEN" "$NAZO_RUSTC" > research/cross-track-audit/encoding/.replay/certificate-replay.json
python research/cross-track-audit/encoding/verify_encoding.py > research/cross-track-audit/encoding/.replay/verification.json
python research/cross-track-audit/encoding/verify_adaptive_decoder.py > research/cross-track-audit/encoding/.replay/adaptive-decoder-verification.json
"$NAZO_RUSTC" --edition=2024 -D warnings -C opt-level=2 research/cross-track-audit/encoding/tree_locator.rs -o research/cross-track-audit/encoding/.replay/tree-check
research/cross-track-audit/encoding/.replay/tree-check > research/cross-track-audit/encoding/.replay/tree-locator-results.json
"$NAZO_RUSTC" --edition=2024 -D warnings -C opt-level=1 --test research/cross-track-audit/encoding/tree_locator.rs -o research/cross-track-audit/encoding/.replay/tree-tests
research/cross-track-audit/encoding/.replay/tree-tests
"$NAZO_RUSTC" --edition=2024 -D warnings -C opt-level=2 research/cross-track-audit/encoding/ordered_tree_locator.rs -o research/cross-track-audit/encoding/.replay/ordered-check
research/cross-track-audit/encoding/.replay/ordered-check > research/cross-track-audit/encoding/.replay/ordered-tree-results.json
```

Do not pass `+1.100.0` to the direct toolchain binary. That selector belongs only
to a rustup shim. If using another installation, first verify its exact release
and Edition 2024 support and record the new path/compiler/binary identity.

The RUP replay reads the original compressed archive in memory and writes no
frozen source. It proves only redundancy of the 145 cuts. The three negative
SAT anchors have separate elementary mathematical arguments in `AUDIT.md`;
this audit has not replayed their native Varisat proof format. The unrestricted
`(4,4,1)` search failures remain no-verdict records.

## Next handoff action

Complete the parent's cross-track integration and issue creation. Do not run a
new solver merely because a prior one timed out. Freeze a changed mathematical
hypothesis, a certificate format, and a bounded discriminating experiment first.
The next scientifically useful step is a charged representation or publication
invariant, not a hardware benchmark of an unproved concurrent algorithm.
