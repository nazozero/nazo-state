# Recovery entry

Issue: #32. Branch: `research/round4-hardware-support-issue32`.
Base: `306d40af3cbf2fa591ddc7735064078ce2000903`.

## Initial checkpoint

Pinned inputs: `SOURCE_SNAPSHOT.json`. Experiment contract: `EXPERIMENTS.md`.
The standalone Rust 1.100.0 / Edition 2024 harness compiles without external crates.
Current hardware admission is blocked: no physical topology/exclusivity evidence;
cycles PMU probe returns ENOENT. Affinity is only a logical-CPU observation.

Active work is confined to this directory. Do not modify other researchers'
branches. Never treat a previous source-only checkpoint as a performance result.

Next actions: complete independent source audits and finite proofs; integrate
hardware-cost-aware variants; freeze/test source; run separate throughput,
latency and allocation-census matrices; retain compact source-bound summaries;
then revise mathematical questions from actual results. Formal isolated-host
measurement remains a separate blocked gate, not a reason to postpone the above.
