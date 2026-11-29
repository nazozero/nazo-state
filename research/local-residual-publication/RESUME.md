# Recovery entry — local-seal accepted, group publication source frozen

Fixed parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Branch: `research/issue-25-local-residual-publication`.
Tracking Issue: https://github.com/nazozero/nazo-state/issues/25.
The Issue records the exact latest pushed results commit. No main merge.

## New checkpoint awaiting its finite run

After the accepted C9 results checkpoint
`469ab19faa2f0be27a2032b155667f7803f1b263`, the commit-coverage criterion yielded
an explicit redundant-coordinate construction. A fixed leaf-pair chord, then
one fixed leaf-group cell, provides a shared final data cell for multi-state
publication. A one-dimensional kernel parameter changes physical repair support
without changing the intended logical residual; its nonzero mode minimizes the
stated one-group correction family. These are new M/C results and independent
finite checker sources, not additions to the Rust tree API.

Freeze all new proof/review/checker sources before running `paired_chords.py`
and `group_cell.py`; use60second subprocess limits and their10second /20,000-image
internal limits. Record source hashes, exact commands and all negative controls.
`HYPOTHESIS_CHORD.md` preserves the candidate and acceptance scope. Existing
Rust code and its accepted C8 source hashes remain unchanged.

## Current accepted scalar state

The strongest scalar construction is `theory/LOCAL_SEAL.md` and
`prototype/src/seal.rs`: fixed hidden root, visible-only replacement,
base16/delta16/generation31/seal1 in one actual AtomicU64, one serial writer,
SC, no cleanup/abort/wrap. Its final path-edge store commits. Every public
point uses only its at-most-three incident words plus full-word validation;
there is no remote phase or anchor lookup. Nonzero depth-L replacement uses
exactly L stores, no extra publication/settlement, preflight or path Vec.

Clean frozen C8 source `a9a3f969c2b460b81127ea04f86b3196514ccb48` passed all ten
focused acceptance commands: format, Clippy, 18 Rust tests, build, actual seal
histories and independent oracle, costs, local-seal model, lifetime arithmetic
and fixed-plane algebra. Its new 80 actual histories include 16 threaded cases.
All four current variant receipts total 1,504 histories including 96 threaded
cases; duplicate historical runs are not extra coverage.

The independent seal model checks 3,388 request prefixes / 30,147 visible labels;
its two selected positive SC spaces contain 3,364 states and 495 histories and
were exhausted. No-validation and seal-first mutations found counterexamples
after 140 and 213 states respectively. Four additional small controls retain
marker erasure, hidden-root misuse, unsupported swap and generation wrap.
Neither the negative state spaces nor arbitrary n3..9 concurrent histories
are claimed exhausted.

All tested code hashes still match the C8 manifest. This results checkpoint
adds evidence, input archives, reviews and documentation; it does not alter the
accepted scalar protocol. Earlier counter/anchor/replacement results remain
bound to their own source checkpoints.

## Published recovery history

| Checkpoint | Commit | Scope |
|---|---|---|
| C1 | `c12c05d3e2414a8648c7321948ea97bf7018dacf` | Isolated frozen hypotheses |
| C2 | `d8ecf95ec6dc5be7dfb0654ce3f6dcb51db38606` | Parent controls, independent history oracle |
| C3 | `e8027acc431cba2ae07bafabdabc1768db010dba` | SC residual theory and first Rust |
| C4 | `44e25bcb3f812abaf089777453fa221fd8bc2cd0` | Boundary evidence; anchor source frozen |
| C5 | `b77046b589a97f2d6d25d206fdb6044bfe5232a7` | Anchor evidence; batch/colored models frozen |
| C6 | `4b73c51bee0afc3814e1ccd09a294ef6521e39a4` | Batch/colored evidence; observable replacement frozen |
| C7 | `35883b216a5143bc8a04cea11f81552a5b946688` | Observable replacement accepted; seal hypothesis and lifetime information |
| C8 | `a9a3f969c2b460b81127ea04f86b3196514ccb48` | Pure local seal proof/source/controls frozen before acceptance |
| C9 | `469ab19faa2f0be27a2032b155667f7803f1b263` | Local seal accepted; exact inputs archived; extended report and recovery |

## Evidence and replay

- `REPORT.zh_CN.md` is the complete current report; `README.md` maps the files.
- `results/verification-manifest.json`: ten-command C8 acceptance, source and
  compiler hashes, exact commands, output hashes and completion.
- `results/checkpoint6-verification-manifest.json`: earlier 17-command acceptance.
- `results/checkpoint5-verification-manifest.json`: earlier 16-command acceptance,
  including prepared batch and fixed-edge-color models.
- `results/history-archive.json` and `results/history-inputs/*.jsonl.gz`: all
  accepted C5/C6/C8 raw inputs, including actual thread observations, with exact
  hashes. Compressed size 57,518 bytes. Archives preserve evidence, not timings.
- `sources/SEAL_REVIEW.md` and `sources/PLANE_REVIEW.md`: independent derivations,
  source-qualified review and costs; checker review retained the scope of each
  positive enumeration and negative witness.

To replay the focused gate from the repository root:

```sh
python3 research/local-residual-publication/verify.py --out /tmp/issue25-seal-verification --focus-seal
```

Omit `--focus-seal` for all four actual harnesses and focused controls; add
`--models` for the larger already accepted models. These are replay commands,
not an instruction to rerun unchanged matrices on every continuation.

## Concrete next research actions

1. **Commit coverage beyond one visible target.** Freeze a minimal case with
   two nonadjacent visible targets, a hidden root and one prepared atomic update.
   Compute `R_Q` and each cell's observed support. Under the current local-seal
   grammar, accept only `R_Q subseteq N(final_cell)`; otherwise preserve the
   exact failure. Explore a charged basis transformation, redundant cell or
   revised local summary that changes this condition. Compare read/write/space
   costs; do not reject a slow first correct construction against engine speed.
2. **Sparse writer planes.** Use the exact allocation rule
   `slot(e,k) exists iff subtree(e) contains an owner-k target`. Implement a tiny
   fixed n6/K2 sorted-owner directory and charge owner keys, offsets, lookups,
   atomic payload and private state. Verify owner-aligned initialization and
   whole-word reads before dynamic ownership or shared logical targets. The
   existing plane algebra checks 960 store merges, not Rust reader histories.
3. **Finite identity reuse.** Start with a two-bit generation and a paused
   reader across repeated replacements; keep the recorded modulo-two ghost.
   State exactly which new observation or representation prevents whole-word
   repetition. The 31-bit layout is a finite horizon, not a tag-reuse solution.
4. **Native access and retirement.** Preserve the silent-reader and acquisition
   gap histories in `LIFETIME_INFORMATION.md`. Pick finite capacities and exact
   immutable handle identity; define when native use becomes authorized and
   when its last use is observed. Polynomial lease algebra is only one exact
   finite representation, not a grant-slot/guard/reclaimer implementation.
5. **Dynamic decoder discovery.** Retain `DYNAMIC_APPEND.md`'s n4→n5 history,
   including a newly invoked query using an old footprint. First verify either
   a full fixed-capacity footprint or fresh-layout validation during zero
   append, counting metadata and retained addresses. Do not infer general
   migration safety from the current fixed-layout proof.
6. **Abort and engine semantics.** Specify commit versus abort evidence before
   adding panic staging. Then separately define FnOnce evaluation, exact TTL,
   declared-footprint isolation and stable-log-before-anchor durability. These
   remain final goals and do not invalidate the narrower accepted stages.

## Isolation, budget and publishing discipline

Read only the fixed parent and this independent branch, plus credited public
primary sources. #19 stays independent and unfinished; only its explicitly
allowed old checkpoint may be used. Do not inspect live branches, workspaces,
recovery status, or take over its search. No original researcher Issue or branch
has been changed by this task.

Before a larger run, freeze the hypothesis, source, command, explicit state
cap, timeout and recovery action in a pushed checkpoint. Each runner command
has a 60-second timeout; the small plane model has a 10-second cap. Keep partial
logs on interruption; budget exhaustion is not a mathematical verdict.

Root is the only Git/Issue writer. Direct git push has no write credential here;
use the connected GitHub tree/commit/ref API with the expected branch head, then
fetch that commit into this checkout. Binary history archives use separately
created base64 blobs; their SHA and decompressed input hashes are verified.
Keep new work on this branch and continue Issue 25. No automatic main merge.
