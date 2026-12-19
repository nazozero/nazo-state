# Performance status and evidence

The independent U and V reviews of `ce961375` have closed. The phase-one
decision adopts `726dd6b3` with disclosed regressions. Full performance
qualification against Kevy Embedded, Redis and Valkey remains outstanding.
The [milestone report](../milestones/phase-one.md) records the final decisions
and missing evidence. The measurements below retain their original source,
executable, harness and environment.

## Independent evidence

The [CNB replication #62](https://github.com/nazozero/nazo-state/issues/62) used
Rust 1.100.0 and official Kevy Embedded 7.0.0. Its eight F9 production inputs match
the inherited F9 source. Ratios were paired within each repetition before taking
their median:

| F9 / official Kevy, no per-operation timing | Pairs | Throughput ratio | Process CPU/op ratio |
|---|---:|---:|---:|
| Default safe read | 6 | 0.980506 | 1.009889 |
| Alternating changed-value write | 3 | 1.348659 | 0.737184 |
| mixed50 | 3 | 1.159503 | 0.840548 |

The paired read CPU difference was +0.829162 ns/op; CPU ratios ranged from
0.987842 to 1.027608. A separate same-process fixed-work diagnostic retained
1.166719 CPU/op and 0.846972 throughput ratios, with all four CPU repetitions
unfavorable. Different termination, resident-table, worker, sampling and generated
code conditions make these separate estimates, not numbers to average or select.

F10's older 1.680639 read CPU ratio compared a private modified-routing Kevy;
the official ratio was 1.505883. Neither establishes a universal 50–68% defect.
The evidence changed without a production-code speedup.
See [F's correction](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7270666353).

CNB mixed50 full-timing P99/P99.9 remained 1.055556/1.079592 against official Kevy,
two of three repetitions unfavorable. Throughput advantage does not establish
tail advantage. Physical isolation and PMU access were unavailable.

## Observer states and first-trigger attribution

Capacity, sampled and full-timing runs each have their own completion count,
CPU and throughput. Timing changed rankings. A percentile cannot be transferred
to another observer state's throughput or repaired by subtracting a timer
constant. Percentiles must never be subtracted to estimate stage latency.

[U12](https://github.com/nazozero/nazo-state/issues/51#issuecomment-7270851647)
located a selected Nazo event's 21.362745 ms new delay inside the pre-API pacer
bracket. Its API wall was 1.580 µs; the next request inherited 21.297699 ms while
its API took 0.640 µs. This retained example is not proven globally first.
FIFO describes propagation; the timer/scheduler/quota/host cause remains unknown.

U9 workers pace themselves against absolute schedules. There is no independent
producer or observed enqueue. The metric is scheduled due time to adapter/API
completion. The 36 CNB open processes used F8/U9, not F9. API wall includes
adapter work, verification, allocation/Drop and descheduling; it is not engine
CPU. A physical attribution needs a continuous same-clock event chain.

## Availability and new acceptance

The public #62 packages contain 17 scripts, 10 tables and 7 environment/source/
assembly records. They omit the full 216 raw receipts/HDRs, complete traces,
five measured ELFs and original profiles/maps. Missing originals are not marked
verified. See [inheritance](../convergence/INHERITANCE.md).

The [original main snapshot](https://github.com/nazozero/nazo-state/tree/306d40af3cbf2fa591ddc7735064078ce2000903)
retains the removed initial experiments and reports. Other fixed research packages
retain both positive and negative observations; unpublished local artifacts
remain labeled local.

Use acceptance (`nazozero/benchmarks`, `nazo-state/`) and the [handoff](../convergence/HANDOFF.md).
Compare official engines and source regressions separately. Keep missing/failed
runs in the denominator, establish semantic equivalence first, and never fill a
final-candidate measurement cell with historical data.

## Archived experiments

[Type-aware updates and checkpoint measurements](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/type-aware-costs/README.md) · [Checkpoint, encoded updates and full-path measurements](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/encoded-path-costs/README.md) · [Unified storage adoption](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/encoded-engine/ADOPTION.md) · [Architecture and experimental history](https://github.com/nazozero/nazo-state/blob/c74fcfe28c3c84032e2f72c8090cd001834d8146/research/encoded-engine/README.md)
