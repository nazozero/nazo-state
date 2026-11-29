# Mathematical physics / discrete state research — round 2

## Identity and restrictions

- Issue: <https://github.com/nazozero/nazo-state/issues/17>
- Branch: `research/math-physics-round2-20261129`
- Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`
- Research cutoff: 2026-11-29, Asia/Shanghai.
- Do not read concurrent second-round research candidates. Only the frozen
  first-round references below are permitted as project research inputs.
- Do not merge main. No novelty or performance superiority has been established.
- Toolchain: exactly Rust 1.100.0, Edition 2024. Existing shared `stable` is
  1.100.1 and must not be silently substituted.

## Frozen first-round inputs

| Track | Issue | Commit |
| --- | --- | --- |
| Concurrency | #2 | `176f2823da04b5c55d5f4d38bcc2077657a9303b` |
| Data layout | #3 | `5fc11dd75f7d51daad150d85bee7c238cb87e671` |
| Independent models | #4 | `077272bbb76d34bf13019087d81b9240439d0a9b` |
| Spacetime | #5 | `9353124e2b9ad346e434d823a42eb5c6b073d64f` |

All four commits have been fetched explicitly, without fetching other research
branches. Read their reports with `git show <commit>:<path>`; do not inspect newer
branch heads. Baseline code is in the repository root.

## Current state

1. All frozen first-round tracks and baseline audited in `FIRST_ROUND_AUDIT.md`.
2. `sources/FLUIDS.md` and `sources/YANG_MILLS.md` retain original papers,
   theorem conditions, pinned Lean sources and independent critiques. Source
   scanning was run; whole third-party Lean developments were not rebuilt.
3. Exact Rust 1.100.0 is installed and verified in
   `/workspace/scratch/d692b3b2d8c8/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu`.
   `results/environment.json` records compiler and hardware evidence. Shared
   stable Rust is 1.100.1; do not substitute it.
4. C0–C4 frozen in `CANDIDATES.md`. `THEORY.md` gives exact discrete assumptions,
   conservative-bound proof links, dirty/heap/pending coverage and cost bounds.
   `PRIOR_ART.md` finds direct precedents for both implemented control protocols.
   No new foundational algorithm has been established.
5. `models/repair_interleavings.py` exhaustively checks 11 positive bounded
   scenarios; 6 negative controls have explicit counterexamples. Raw total:
   13,828 states / 29,085 transitions. `models/REPAIR_REVIEW.md` gives a separate
   induction and implementation mapping. This is not a Lean kernel proof.
6. Safe std-only Rust fixed-slot controls are in `prototype/`: scan, global-flat
   conservative minimum, binary conservative tree, dirty-inbox private heap.
   Native values, exact explicit-tick reads, once-only callbacks, ownership,
   expiry, delete/reuse and callback-panic checks are included. No arbitrary-key,
   dynamic-growth, transaction or durable implementation is claimed.
7. Host exposes 9 virtual CPUs; CPU topology/cgroup control are absent. Exclusive
   physical resource ownership is **not established**. Formal hardware tests
   remain blocked; CPU affinity only permits clearly labelled diagnostics.
8. Local HTTPS git push has no credentials. Checkpoints are pushed with the
   authenticated GitHub Git Data API, then fetched and reconciled locally. Use
   fast-forward updates with the expected branch SHA; never overwrite others.
9. Initial measurement review is retained in `MEASUREMENT_REVIEW.md`. Source
   `1f3b90266c7b64b01c5d6f0790b087c7f4e1381a` produced 30 smoke and 285 initial
   shared-host diagnostic runs, with matching checks across all controls. Raw
   samples, exact commands, source/binary hashes, CPU/RSS scope and summaries are
   in `results/smoke/` and `results/initial/`. These are component diagnostics,
   not isolated hardware experiments or full-engine comparisons.
10. Initial evidence rejects a general win: trees reduce sparse expiry checks
    but pay ancestor synchronization on shortened deadlines; inbox deferral
    moves work into cleanup and loses on concentrated stale/dense cases. Before
    any stronger conclusion, add known O(n) dense rebuilding to both heap modes.
11. Adaptive bulk constructors now exist for both eager/deferred heaps. They
    switch after a prefix of T=ceil(n/(floor(log2(n))+1)) individual repairs only
    when another repair is required, then refresh all n slots and heapify.
    THEORY documents dirty/snapshot coverage and the distinct n+T inspection
    bound. All 51 prototype release tests, Clippy and formatting checks passed;
    `results/validation-adaptive.json` identifies the validated source/binary.
12. `COMPARISON_CONTRACT.md` freezes current Valkey/Kevy source identities,
    isolates mismatched durability/ownership semantics, and states physical
    resource admission requirements. No whole-engine timing has been admitted.
13. `ADAPTIVE_REVIEW.md` independently permits the targeted diagnostic batch
    with no blocking defect. All 42 seven-control smoke cases passed and are
    retained in `results/adaptive-smoke/`. Do not claim threshold optimality.
14. The strengthened 294-run matrix is complete: `results/strengthened/` retains
    raw samples, all rows, hashes, build receipt, summary and interpretation.
    All outcomes match across controls; raw-to-CSV phase/rank checks passed.
    Dense rebuilding improves these heap controls but does not produce a
    general winner. Both large datasets remain shared-host component diagnostics.
15. `NEXT_QUESTIONS.md` and `models/fairness_lasso.py` add a verified two-slot
    starvation cycle despite exact index/bounded inventory/continued process
    service. Two restricted positive controls finish the stable target within
    two cleaner actions. Total 13 states/16 transitions, complete reduced graphs
    in `results/fairness-model.json`; root rerun was byte-identical and reviewed
    in `models/FAIRNESS_REVIEW.md`. This is known scheduling theory, not novelty.
16. Proposition P is now checked in `models/phase_inventory.py`: three positive
    cases exhaust 18,765 states / 85,916 transitions, four negative controls
    return short traces, and two operational lassos are verified. The saved
    result was reproduced byte-for-byte by the root. See the author's
    `models/PHASE_REVIEW.md` and the separate `models/PHASE_INDEPENDENT_REVIEW.md`.
    Grouped and split-step counts are distinguished; these are fixed-slot finite
    SC-style models, not a Lean or complete Rust memory-model proof.
17. `REPORT.md` consolidates the Chinese scientific checkpoint. Its completed
    pre-phase claims and tables were independently reviewed; corrections to
    publication-boundary quantification, Box payload address evidence and median
    scope are retained in `REPORT_REVIEW.md`. No original foundation is claimed.
18. `sources/TRANSACTION_CERTIFICATES.md` freezes a second local-to-global
    question after reading original SSN, ESSN and transactional-memory lower
    bounds. `models/transaction_certificates.py` and its saved JSON enumerate
    all 4,165 directed simple graphs on 1..4 vertices. Exact static SSN/ESSN
    accepted no cycles; the one-hop approximation accepts 3 cyclic n=3 and
    223 cyclic n=4 graphs. This is a known graph certificate, not a concurrent
    transaction protocol. `models/transaction_certificates_audit.py` separately
    uses Floyd closure, backward BFS and edgewise inequalities. All 16,660
    boolean verdicts, 16 complete bitsets and 5 minimal separating examples
    match. The root reran this independent checker with an identical receipt.
    See `models/TRANSACTION_CERTIFICATES_REVIEW.md` for proof and runtime limits.
19. `models/dynamic_directory.py` and `results/dynamic-directory.json` complete
    13 reduced ideal-atomic graphs: 136 states / 170 transitions. They separate
    a repeated bidirectional relocation lasso, bounded growth versus an
    unbounded parameter induction, current-deadline TTL rechecking versus
    exact-incarnation deletion, and a fixed-inventory positive control with
    assumed atomic identity resolution. Root rerun was byte-identical and a
    separate transition audit agreed. See author, critique and root-review
    documents under `models/DYNAMIC_DIRECTORY_*`. General dynamic growth,
    protected lookup and reclamation are not thereby implemented or proved.
20. `sources/DYNAMIC_DIRECTORY_PRIOR_ART.md` completes a focused source audit:
    split-ordered lists, forwarding/traversal, Ctrie snapshots, incremental and
    moving GC, hazard/epoch/RCU reclamation, and generational handles. Eight
    versioned source blobs are identified. Ctrie is a stronger inventory control
    than weak iteration; Dijkstra's old reference-migration counterexample is
    directly relevant. No originality gap or full upstream verification is
    claimed; inaccessible and unbuilt sources are explicitly listed.
21. The Chinese `REPORT.md` now includes dynamic-directory results, exact
    transaction certificates, the independent bitset audit and their runtime
    limits. Earlier experiment data and the Rust implementation are unchanged.
    No new formal hardware run, whole-engine superiority or originality claim
    has been added. `REPORT_EXTENSION_REVIEW.md` independently checked the
    added sections/tables and confirmed two scope clarifications (reduced
    graphs, and n=4 versus aggregate rejection counts). The issue remains open
    and no main merge was requested.

## Next executable actions

1. Keep the original and strengthened evidence immutable; no further broad
   diagnostic matrix is justified before a concrete new hypothesis.
2. The initial dynamic-directory models and primary-source prior-art audit are
   now complete. Decide whether a concrete coordination advantage remains
   before writing new Rust. A successor model must split
   handle load, location protection, migration publication and validation;
   fixed inventory with ideal atomic resolution is not a solution to these
   implementation obligations. Do not extend the fixed-N/identity bounds to
   dynamic directories without a new proof or relabel known segmented maps,
   stable handles, forwarding and snapshots as original.
3. Keep exact source/binary/compiler hashes with every measurement. Do not use
   a later source tree to explain older results. Re-run correctness and Clippy
   only when a substantive implementation/review change requires it.
   The graph control and its separate reachability audit are complete. Any
   runtime successor must model dependency publication, validation and commit
   as different steps, and check simultaneous local-view certification before
   drawing a concurrency conclusion. Two individually passing graphs can have
   a cyclic union; committed-graph acyclicity does not establish opacity.
4. Evaluate whether any proposed mathematical transfer remains beyond known
   techniques. Retain failed originality/performance hypotheses and specific
   next research questions. No broad-engine speedup or merge is authorized by
   component results.
5. Commit and push each effective step and update Issue #17. Leave this research
   open until originality, full semantics, hardware and independent-review gates
   appropriate to any claimed contribution are actually met.

## Local commands

For a fresh machine, clone only this research branch and install the exact
compiler, then verify `rustc +1.100.0 -vV` against the saved environment record:

```sh
git clone --single-branch --branch research/math-physics-round2-20261129 https://github.com/nazozero/nazo-state.git
rustup toolchain install 1.100.0 --profile minimal --component clippy --component rustfmt
```

Do not fetch or read other round-two branches/issues to recover this task. The
four frozen first-round SHAs above are the only project research inputs beyond
baseline and this branch. Recreate local absolute paths as needed; none of the
algorithm/model scripts requires the old scratch directory. Existing result
directories are evidence, so choose a new output directory for any later run.

The exact compiler bin directory must precede `/usr/bin` in PATH. Use an isolated
`CARGO_HOME` and run from the repository root:

```sh
cargo test --manifest-path research/math-physics-round2/prototype/Cargo.toml --locked
cargo clippy --manifest-path research/math-physics-round2/prototype/Cargo.toml --all-targets --locked -- -D warnings
python3 research/math-physics-round2/models/repair_interleavings.py
```

The crate toolchain file pins 1.100.0 for an ordinary rustup installation. The
local manually installed toolchain works via its direct `bin` PATH. Large
third-party checkouts, downloaded papers and build products are scratch inputs;
the repository keeps immutable URLs, source hashes and the evidence ledger.

## Research gates

- Correctness: explicit state machine, linearization/isolation assumptions,
  reclamation safety, exact expiry, wraparound and crash semantics where relevant.
- Originality: distinguish established techniques, engineering combinations,
  new restricted lemmas, and unproven research hypotheses.
- Experiments: preserve raw observations and seeds in small complete datasets;
  never call shared-host diagnostics an isolated performance result.
- End condition: no local prototype, session boundary or exhausted context closes
  the research. Leave unresolved gates and a concrete continuation path visible.
