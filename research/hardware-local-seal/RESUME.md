# Recovery entry

## Frozen starting point

- Tracking issue: https://github.com/nazozero/nazo-state/issues/33
- Branch: research/round4-hardware-local-seal
- Parent: 35379f847c97405391c0cd38ada2b287a19476a8 (Issue #25 C11)
- Source entry: research/local-residual-publication/prototype/src/seal.rs
- Exact compiler: /home/agent/.cargo/bin/cargo +1.100.0
- Current stage: C1, frozen hypotheses and experimental contract; not results.

## Hypotheses and bounded next actions

H1: the diagnostic parent state-machine interface carries meaningful scalar
CPU cost independent of its algebra. Compare same SC semantics with straight
line collection/decoding, degree-one single-load specialization, direct atomic
and lock baselines. Do not attribute all improvement to new mathematics.

H2: serial-writer Release installation and Acquire first collection may make
matched double collection a coherent writer-prefix without SC stores. Prove
with happens-before/write-read coherence, test explicit invalid weakened
variants, and preserve no-wrap/one-writer requirements. No performance claim
or accepted weak-memory protocol before independent proof review.

H3: the kernel parameter should minimize cache-line support, not installed
cell count. Derive an exact line-aware objective, retain a counterexample to
cell mode optimality, implement a fixed small group. Charge group discovery,
preparation, reads, stores, retry and shared hot-line costs.

H4: finite generation reset requires observation of quiescence or prevention
of new readers. Silent paused readers + unchanged reuse rule is unsafe. Native
borrows require independent lifetime evidence. Add finite models before unsafe
code; do not infer reclamation from scalar snapshot validation.

H5: sync-before-publication should be examined as a crash cut-point protocol,
including precommit installs and later implicit folding. A durable intent with
commit before in-memory publication may be recoverable; exact failed-sync and
panic behavior must be declared. Crash models are not durable-engine tests.

## Execution budget and evidence

Before each costly run, save commands/source/budget and commit/push this entry.
Initial verification commands each capped at 60 s; initial timing process at
60 s, full campaign at 5 minutes with short runs and three repeats. Preserve
small summaries, hashes, counterexamples and replay scripts; no large traces.
Virtualized CPU and PMU/affinity limits must be recorded. Timing overhead and
uncontrolled load can dominate; results are exploratory on the observed host.

## Next exact command

Add executable minimal scalar/group harness, run exact Rust tests and inspect
optimized assembly. First reproduce the parent focused gate:

    PATH=/home/agent/.cargo/bin:$PATH python3 research/local-residual-publication/verify.py --out /tmp/nazo33-parent --focus-seal

Do not rerun large unrelated mathematical searches. Do not inspect #19 live.
