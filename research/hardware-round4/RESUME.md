# Recovery entry

Issue: #32. Branch: `research/round4-hardware-support-issue32`.
Base: `306d40af3cbf2fa591ddc7735064078ce2000903`.

## Fixed checkpoints

- C0 `a99b4642e381110dad9a3373a2648340814ef81b`: predecessor source inventory and experiment contract.
- C1 `a599a63b8284f3f243430e9f719d9fae6f72dfaf`: first complete executable kernels and proofs.
- C2 `e748e7301283b7c5d0ca4c039e3c926e1117aa6b`: canonical fused seal selection and continuous marked repair; retains C1 evidence.
- C3 `17c4ca28c8e4dea141d6d5a52ea5f82f6537c64f`: binary-fiber physical controller and pinned supplemental screen; retains C2 evidence.
- C4: final evidence/report revision; its immutable commit is linked from Issue #32. No measured harness source changed after C3.

Pinned inputs: `SOURCE_SNAPSHOT.json`. Experiment contract: `EXPERIMENTS.md`.
The standalone Rust 1.100.0 / Edition 2024 harness compiles without external crates.
Current hardware admission is blocked: no physical topology/exclusivity evidence;
cycles PMU probe returns ENOENT. Affinity is only a logical-CPU observation.

Active work is confined to this directory. Do not modify other researchers'
branches. Never treat a previous source-only checkpoint as a performance result.

## Completed evidence

C1: 519 rows (405 throughput, 56 latency, 58 census), retained in
`results/c1-exploratory.csv`. Source/binary remained unchanged during the matrix.
Every unavailable PMU count remains null. The source binding and environment are
in the adjacent provenance JSON. Local work directories and binaries are ignored.

C2: 196 additional rows (180 throughput, eight latency, eight census), retained
in `results/c2-targeted.csv`. All 17 matched generic/fused line-policy runs have
the same checksum, store count and modeled line support. All 32 churn rows move
exactly two survivors each cycle. The actual C2 binary's timed group/direct
atomic paths retain their machine memory instructions; see `evidence/c2-machine-code.json`.
C1's overwritten binary could not be hash-reproduced by one separate-path build;
that attempt is retained without substituting the new binary for the measured one.

C3: 145 rows (125 throughput, 13 latency, seven census), retained in
`results/c3-layout.csv`. All 41 line/compiled pairs have equal actual geometry,
checksum, native transfers and address envelopes. A separate fixed-predecessor
screen adds 92 rows (69 throughput, 23 census) for #24/#27/#29, with byte-identical
source exports, single logical CPU0, before/after integrity and matching digests.
Complete totals: 952 rows, split 779/77/96. Formal hardware remains blocked.

Read `REPORT.zh_CN.md`, `MEASUREMENTS.md`, `SUPPLEMENTAL_RESULTS.md` and the
independent review before selecting a new experiment. Local correctness gates:
21 main harness tests plus three supplemental focused tests; no full-engine
acceptance is implied. Actual tail sample counts are per row/role; multithread
samples are not universally 100,000 per process.

The audit found and corrected biased hash-bit latency sampling and a stale-binary
source-binding shortcut before accepted measurements. C1 exposed expensive
generic seal selection and a fixed marked update that stops repairing. C2
addresses these with a proved canonical specialization and a forced-repair trace,
without weakening the candidate's stated operation contract.

## Reproduction

From repository root, with Rust 1.100.0 installed:

```sh
cargo +1.100.0 test --manifest-path research/hardware-round4/harness/Cargo.toml --offline
python3 research/hardware-round4/tools/run.py --profile explore --repetitions 3 --cpus 0,1,2,3,4,5,6,7 --tails --census --output research/hardware-round4/work/full-explore
python3 research/hardware-round4/tools/retain.py research/hardware-round4/work/full-explore --name reproduced-exploratory
```

Use the exact C1 checkout to reproduce the C1 case matrix. C2 adds new cases.
CPU numbers must be replaced with an actually available, recorded logical mask.
This command produces exploratory evidence only. Formal mode deliberately
refuses to self-certify physical reservation; follow `EXPERIMENTS.md` for the
separate host-admission evidence before any formal claim.

Completed C3's targeted matrix and supplemental screen. C3's aligned benchmark containers fix the same
address phase for enumerated/compiled policies and charge all padding. The
original blocks still receive eight-phase correctness validation. Never combine
C1 and C3 absolute timings as an implementation-only speedup, because their
benchmark container layouts differ. Full variable-key concurrent lifetimes, expiry and
renewal, compositional transactions and durability remain separate engine gates.

## Next admitted work

`NEXT_ACTIONS.md` specifies proof obligations and acceptance criteria. Physical
resource admission and supported PMU calibration are tracked in
[Issue #35](https://github.com/nazozero/nazo-state/issues/35). The highest
algorithmic question is a searchable exact-key locator jointly closed with
local representation/repair; the newest restricted construction is the #27
streaming-witness lemma, not yet implemented or measured. Do not repeat old
matrices merely to improve medians. No background benchmark remains running.

To recheck retained artifacts at this final evidence revision without timing:

```sh
python3 research/hardware-round4/scripts/audit_artifacts.py
python3 research/hardware-round4/scripts/summarize_supplemental.py research/hardware-round4/results/supplemental-c3.jsonl research/hardware-round4/results/supplemental-c3-summary.json
```

For historical timing reproduction, first use the corresponding fixed source
checkout. C2/C3 exact main-run commands are in `MEASUREMENTS.md`; the supplement's
export/build/test/run commands are in `supplemental/README.md`, with full source
checkpoint `17c4ca28c8e4dea141d6d5a52ea5f82f6537c64f`. The CPU mask and host
receipt must reflect the actual new environment. Regeneration is a new run,
not retrospective physical admission of the original observations.
