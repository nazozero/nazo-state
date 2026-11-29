# Cache-line orbits and metric-aware identity moves

Fourth-round research tracked in [Issue #34](https://github.com/nazozero/nazo-state/issues/34).
Branch: `research/34-cache-line-orbits`. This directory contains research, not a replacement production engine.

## Frozen evidence

- Production baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
- Exact-orbit family (#26): `9ab062fb5cf074a67ec35a49772ce7c636f48e9d`.
- Exact identity / marked Graver (#28): `16a49082ccec43d00c354bae1e640487ecfb5a52`.

## Cost contract

A physical operation is charged for the union of read/written cache lines, dependency chains, executed instructions and branches, moved bytes, allocations, retained capacity, stable-owner indirection, and shared ownership transfers. Logical record movement is not hardware cost. Wall-clock timing is reported separately from model counts. Address proximity is not assumed to predict cache hit latency.

All implementations and measurements use Rust 1.100.0 / Edition 2024. Exact full keys, non-Clone values, deletion results and live-object addresses must survive all claimed operations. A single-thread map, a lock-wrapped map and the Nazo-State engine are different semantic tiers.

## First falsifiable candidates

1. Compile the certified 79-state local representation into a 64-byte descriptor region and constant-time comparison/transition tables. Retain a literal parent decoder as a control. Test query-specific lazy decoding.
2. Study fixed-endpoint identity moves under equal-weight metric and line-activation costs. Test whether path-shortcut arguments remove the arbitrary pair-cost obstruction, and preserve unequal-weight counterexamples.
3. Use identical exact-key routing and ownership fixtures for the implicit family and an explicit descriptor control. Routing alone is not a new algorithm. Search for improvements justified by the representation itself.

## Status

C0 freezes inputs, environment, and the first hypotheses before timing. See `RESUME.md`. No performance or worldwide novelty claim is accepted at intake.
