# Research and evidence contract

The current engine is a baseline, not an architectural constraint. Research may replace every internal design but must state the observable semantics of each experiment.

## Models and obligations

Distinguish bit complexity, word RAM (state the word width and allowed instructions), cell probe (computation is free), comparison model, cache-line transfer model, and actual CPU execution. State key length, universe, value size, space, preprocessing, randomization, adversary, failure probability, amortized versus worst-case bounds, and online versus known future queries. An ETH-based conditional lower bound does not become an unconditional lower bound, and refuting its premise does not construct a faster dictionary.

Full-engine claims preserve `docs/semantics.md`: native values and borrowed callbacks; exact logical TTL; linearizable single-key operations; complete declared-key transactions; once-only callbacks and staged panic behavior; safe lifetime/destruction; and, when enabled, synchronous durable atomic recovery. Component prototypes must state missing features and cannot be entered into full-engine ranking tables.

## Sources and novelty

Use original papers, exact algorithm definitions, theorem/axiom statements, proof code, and identifiable independent assessments. Record URL, version/date, inspected location, proof scope and what was not verified locally. Neither a publication abstract nor an error-free compilation establishes that the intended theorem was proved. Do not assume a recent claim is false because it contradicts old knowledge; do not assume it is true because it is recent.

Separate published prior art, elementary deductions, new hypotheses, restricted proven lemmas, bounded tests, and hardware observations. Combinations, renamed schemes and tuned parameters are not substantial originality. Preserve unsuccessful constructions, counterexamples and null outcomes.

## Scientific maturity (user clarification, 2026-11-29)

This is foundational science, not selection among production algorithms. Assess each result at its actual stage: mathematical discovery, theoretical construction, experimental prototype, mature algorithm, or engine integration. The final semantic/performance contract remains unchanged, but it is not an admission gate for early mathematical exploration.

A finite theorem, incomplete model, slow first implementation, or presently missing engine application does not reject a research direction. Distinguish costs proved necessary in a stated model from costs of one representation, construction, or implementation. Retain promising local properties and examine generalization, transformations, dimension reduction and new mathematical tools. Treat counterexamples as evidence about structure and possible revised hypotheses, not automatic termination. A refuted concrete hypothesis cannot be promoted to impossibility of a whole theory.

Every disposition must name its scope and maturity. Preserve valuable intermediate results and create focused follow-up issues when needed. A new foundation may be worth studying before it can satisfy native-value, concurrency or production performance requirements; its potential migration path must nevertheless be stated honestly.

## Experiments

All Rust candidates and Rust baselines use exact Rust 1.100.0 and matching code-generation settings. Valkey is a C engine and must have its C compiler recorded; it cannot literally be built with rustc. Kevy and other Rust controls must use the same pinned Rust compiler. Compare equivalent API and persistence contracts; charge preparation, hints, deferred maintenance and final drain. Test long histories and adversarial as well as favorable distributions.

Formal experiments require exclusive hardware resources, recorded physical topology/SMT/NUMA and placement, and no overlapping benchmarks. Taskset alone is insufficient. Count CPU cycles/instructions/cache misses when accessible and specify raw PMU events; count algorithmic probes, atomic instructions, allocation calls and bytes separately. Missing PMU data is missing, not zero. Report throughput, tails, memory/space, multi-core scaling and synchronization costs with raw per-run aggregates and sampling counts. Screening in a shared environment is explicitly exploratory.

Retain complete compact raw results, deterministic generators/seeds, source/compiler manifests, logs and failure outcomes. Avoid huge reproducible trace files and binaries in git. New `unsafe` is disallowed unless necessary, proved sound, and verified; safe prototypes are preferred.

## Governance

Issue #19 and this branch are the independent research record. Only pinned first-round results and published external prior art may be read from other investigations. Commit/push every completed effective research step and update the issue body. Save recoverable state before long work. Never merge to main without independent review; never equate a session boundary with completed research.
