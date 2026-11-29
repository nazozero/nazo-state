# Dependency frontiers with stable certificates — Issue #29

Independent foundational research from the exact audit checkpoint
`e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Branch: `research/dependency-frontier-20261129`.
Task: [#29](https://github.com/nazozero/nazo-state/issues/29).

## Results

Within the finite up-growing width-two model, this checkpoint establishes:

1. A matching online strategy and adaptive adversary for explicit two-chain
   reassignment. The optimal worst-step budget is zero through three events,
   and `floor(N/3)` for horizon `N>=4`.
2. A fixed-orientation strategy where each event changes its conceptual chain
   at most once, with total reassignment at most `max(0,N-3)` for this strategy.
3. A stable two-word event-stamp construction. Given `d` actual parent handles,
   insertion uses `O(d+1)` logical word operations; historical membership and
   generated ideal union/intersection use constant word operations. No old
   stamp, color index, tail range or expression node is rewritten. The final
   safe Rust prototype is [pair_clock.rs](pair_clock.rs).
4. Complete accepted-prefix control replay and at most two closure-equivalent
   predecessor heads per event. Sparse durable-ideal continuation is a separate,
   unresolved problem with concrete negative controls.
5. A first-missing-event width-drop lemma for recoverable ideals: after the
   first missing event, retained later events have width at most `w-1`.

The adaptive-cover/online-dimension foundation is existing work, as are vector
clocks and persistent data structures. The source audit separates these from
the exact derivations, implementation interfaces and evidence recorded here.
Worldwide priority and engine performance superiority are not established.

## Read and reproduce

- [中文研究报告](REPORT.zh_CN.md): findings, explanation, costs and next task.
- [Recovery entry](RESUME.md) and [portable verification](VERIFY.md).
- [Sharp recourse and structural proofs](math/RESULTS.md).
- [Index-free threshold proofs](certificates/THRESHOLDS.md).
- [Independent pair-clock review](math/PAIR_CLOCK_REVIEW.md).
- [Generic adaptive-cover clock derivation](sources/ADAPTIVE_CLOCKS.md) and
  [primary-source positioning](sources/PRIOR_ART.md).
- [Sparse recovery obstruction and width drop](certificates/SPARSE_RECOVERY.md).
- [Rust comparison receipt](refinement-checks.json),
  [operation counts](operation-counts.json), and [environment](environment.json).

## Scope

Rust 1.100.0, Edition 2024, standard library, safe sequential prototypes.
Old comparisons are immutable; new events are maximal; width is at most two;
the supplied parent edges are complete; IDs are stable and never reused.
Only certificates generated from accepted principal stamps and zero by max/min
are promised. Arbitrary numeric pairs, general semantic certificate equality,
late edges, arbitrary deletion, multiwriter publication, native payload lifetime
and physical persistence require further proofs.

One pair stamp is 16 bytes on the recorded x86_64 build. The history container,
allocation growth, payload effects, arbitrary external identity lookup and WAL
framing are additional. There is no Rust 1.95 fallback or full-engine timing
claim. Changes are confined to this research subtree; main is not merged.
