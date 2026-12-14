# A embedded default release acceptance measurements

144 verified windows; 44 cells × 6 rounds; paired ratio medians. All observations retained.

Cycle P99 samples one complete GETDEL/validate/drop/SET pair per 16 pairs; throughput counts pairs. Native/owners P99 samples one complete call per 16 calls. Commands/request P99 measures a batch of 16 commands; lifecycle P99 measures 16 complete connection lifecycles. No batch percentile is divided or relabeled as a call percentile.

Lifecycle throughput counts connections; retain executes 32 PING commands before dropping each connection. Process PSS/RSS includes drivers, values, sample arrays and linked code. It is not the engine's owned-allocation counter or process peak RSS.

## candidate / pr

| Cell: surface/op/callers/value B | Throughput Δ | CPU/unit Δ | P99 Δ | P99.9 Δ | PSS Δ KiB | Throughput better/6 |
|---|---:|---:|---:|---:|---:|---:|
| cycle/equal/1/64 | +0.26% | -0.24% | -3.95% | -3.33% | +0.0 | 4 |
| cycle/equal/4/64 | +48.13% | -31.70% | -42.38% | -39.47% | +35.0 | 6 |
| cycle/skewed/1/4096 | +12.69% | -11.26% | -8.17% | -4.87% | +65.5 | 6 |
| cycle/skewed/4/4096 | +20.69% | -17.11% | -19.51% | -34.79% | -46.0 | 6 |
| cycle/variable/1/4096 | +9.10% | -8.34% | -12.12% | -7.75% | +11.0 | 6 |
| cycle/variable/4/4096 | +10.94% | -13.79% | -14.44% | -33.93% | +610.5 | 5 |

## candidate / main

| Cell: surface/op/callers/value B | Throughput Δ | CPU/unit Δ | P99 Δ | P99.9 Δ | PSS Δ KiB | Throughput better/6 |
|---|---:|---:|---:|---:|---:|---:|
| cycle/equal/1/64 | -19.06% | +23.55% | +8.33% | +3.44% | +1143.0 | 0 |
| cycle/equal/4/64 | -8.41% | +11.95% | +26.67% | +17.66% | +1207.0 | 0 |
| cycle/skewed/1/4096 | -1.84% | +1.89% | -12.70% | -10.45% | +1187.5 | 1 |
| cycle/skewed/4/4096 | +2.14% | +1.53% | -6.57% | -12.78% | +1135.0 | 5 |
| cycle/variable/1/4096 | -0.63% | +0.64% | -7.72% | -5.92% | +1185.5 | 3 |
| cycle/variable/4/4096 | +2.11% | -0.87% | -16.41% | -26.86% | +1266.0 | 3 |

## self / pr

| Cell: surface/op/callers/value B | Throughput Δ | CPU/unit Δ | P99 Δ | P99.9 Δ | PSS Δ KiB | Throughput better/6 |
|---|---:|---:|---:|---:|---:|---:|
| cycle/equal/1/64 | +0.29% | -0.28% | -0.38% | -0.33% | +0.5 | 4 |
| cycle/equal/4/64 | -0.79% | +0.88% | +0.00% | +0.85% | +55.5 | 2 |
| cycle/skewed/1/4096 | -0.44% | +0.44% | +0.00% | +1.25% | +3.5 | 2 |
| cycle/skewed/4/4096 | +0.21% | +0.17% | -0.81% | -1.82% | -13.0 | 3 |
| cycle/variable/1/4096 | +1.43% | -1.41% | -4.82% | -1.06% | +42.5 | 6 |
| cycle/variable/4/4096 | +8.47% | -5.44% | -19.46% | -25.75% | +954.0 | 5 |

