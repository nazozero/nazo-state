# Round 4: original algorithms under physical costs

Tracking: [Issue #32](https://github.com/nazozero/nazo-state/issues/32).
Independent branch: `research/round4-hardware-support-issue32`, based on
`306d40af3cbf2fa591ddc7735064078ce2000903`.

This investigation alternates exact mathematical work, executable prototypes,
hardware discrimination and revised theory. A restricted new construction may be
valuable while slower than a mature control. Neither a smaller abstract count nor
a noisy timing result establishes an engine speedup.

## Current checkpoint

C4 evidence/report checkpoint; exact link is maintained in Issue #32. Measured
source remains C1 at
`a599a63b8284f3f243430e9f719d9fae6f72dfaf` and C2 at
`e748e7301283b7c5d0ca4c039e3c926e1117aa6b`, and C3 at
`17c4ca28c8e4dea141d6d5a52ea5f82f6537c64f`. C1 retained 405 throughput,
56 latency and 58 allocation-census rows; C2 added 180 throughput, eight latency
and eight census rows. C3 retained 125 throughput, 13 latency and seven census
rows, plus a supplemental 69 throughput/23 census rows. Total: **952 rows
(779 throughput, 77 latency, 96 census)**, all exploratory and source-bound.
`results/c1-exploratory-provenance.json` records the binary, compiler, full source
hashes and unavailable PMU status. `SOURCE_SNAPSHOT.json` pins the predecessor
inventory; `audit/` covers the earlier rounds and independent cross-review.

The first measurement-to-theory feedback produced an exact sufficient-statistic
seal optimizer with the same canonical choices as the generic physical-support
optimizer, and a changing-target #28 workload that forces repair on every cycle.
The implicit-layout search cost also led to a binary-fiber controller theorem,
checked certificate and a Rust prototype. C3 uses the same safe aligned container
for its layout comparisons and charges padding; C1 inline address phases differed
and are not a same-geometry ablation. The supplemental screen makes #24/#27/#29
fixed predecessor prototypes directly executable under exact scoped controls.
These are scoped research results, not a complete
engine or a verified physical-hardware speedup. All work stays in this directory.

Rust is exactly **1.100.0**, Edition **2024**. The standalone harness has no crate
dependencies and does not inherit the baseline package's historical MSRV.

```sh
cargo +1.100.0 test --manifest-path research/hardware-round4/harness/Cargo.toml --offline
cargo +1.100.0 build --manifest-path research/hardware-round4/harness/Cargo.toml --release --offline
research/hardware-round4/harness/target/release/bench --list
```

## Acceptance stages

1. Scoped mathematical statements and independently checked finite witnesses.
2. Correct executable prototypes with exact identities and native value ownership.
3. Source-bound exploratory measurements with explicit unavailable metrics.
4. Physically isolated, counter-supported measurements on a verified host.
5. A complete engine comparison with equivalent semantics, including reclamation,
   TTL, callbacks, transactions and persistence when claimed.

The current executor cannot pass stage 4: physical exclusivity and topology are
unverified and `perf_event_open` for cycles returned ENOENT. Binding to a visible
logical CPU succeeds but does not prove physical isolation. CPU cycles,
instructions, cache misses, branch misses and coherence traffic remain unavailable;
wall-clock nanoseconds are not converted to any of those metrics.

`EXPERIMENTS.md` is the shared experiment contract. Keep binaries, raw latency
samples and bulky profiling outputs in ignored `work/` or `harness/target/`.
Retain only compact aggregate rows, verification receipts, provenance and exact
reproduction commands.

## Reading order

- `REPORT.zh_CN.md`: complete Chinese research report, findings and limits.
- `EXPERIMENTS.md`: shared semantics, measurements, resource admission and calibration.
- `HARDWARE_MODEL.md`, `CAPABILITIES.md`: physical-cost hypotheses and actual semantic coverage.
- `audit/`: predecessor scope, hidden costs, compatibility and independent review.
- `theory-seals.md`, `theory-layouts.md`, `theory-controller.md`, `theory-block-observability.md`: exact new statements and their limits.
- `MEASUREMENTS.md`, `COORDINATION.md`: completed evidence and fixed fourth-round handoffs.
- `SUPPLEMENTAL_RESULTS.md`: complete #24/#27/#29 results and a new streaming-witness lemma.
- `supplemental/README.md`: pinned #24/#27/#29 component screen and reproduction.
- `results/` and `evidence/`: compact measurements and source-hashed finite certificates.
- `RESUME.md`: fixed checkpoints, executable commands and outstanding gates.
- `NEXT_ACTIONS.md`: mathematical follow-ups and the blocked physical-host task [#35](https://github.com/nazozero/nazo-state/issues/35).

The final independent document review passed. `scripts/audit_artifacts.py`
rechecks all retained data/source bindings, the 17 C2 equivalent-trace pairs,
41 C3 equivalent-geometry pairs and supplemental checksum domains without
rerunning timing. Its receipt is `evidence/final-artifact-audit.json`.

