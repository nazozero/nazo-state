References: candidate=4ab8844f; pr=62f751a0 (H54 integration); self=the same pr executable; main=6b95449d.

# A embedded default release acceptance measurements

144 verified windows; 6 cells × 6 rounds; paired ratio medians. All observations retained.

Cycle P99 samples one complete GETDEL/validate/drop/SET pair per 16 pairs; throughput counts pairs. Native/owners P99 samples one complete call per 16 calls. Commands/request P99 measures a batch of 16 commands; lifecycle P99 measures 16 complete connection lifecycles. No batch percentile is divided or relabeled as a call percentile.

Lifecycle throughput counts connections; retain executes 32 PING commands before dropping each connection. Process PSS/RSS includes drivers, values, sample arrays and linked code. It is not the engine's owned-allocation counter or process peak RSS.

## candidate / pr

| Cell: surface/op/callers/value B | Throughput Δ | CPU/unit Δ | P99 Δ | P99.9 Δ | PSS Δ KiB | Throughput better/6 |
|---|---:|---:|---:|---:|---:|---:|
| cycle/equal/1/64 | -0.30% | +0.30% | -0.38% | +0.33% | +36.5 | 2 |
| cycle/equal/4/64 | +49.58% | -32.30% | -42.42% | -43.81% | +8.0 | 6 |
| cycle/skewed/1/4096 | +12.59% | -11.16% | -9.68% | -5.87% | +27.5 | 6 |
| cycle/skewed/4/4096 | +21.39% | -17.73% | -19.49% | -30.97% | -47.5 | 6 |
| cycle/variable/1/4096 | +8.86% | -7.68% | -11.24% | -8.75% | -60.0 | 6 |
| cycle/variable/4/4096 | +9.71% | -14.23% | -10.52% | +37.25% | -54.5 | 5 |

## candidate / main

| Cell: surface/op/callers/value B | Throughput Δ | CPU/unit Δ | P99 Δ | P99.9 Δ | PSS Δ KiB | Throughput better/6 |
|---|---:|---:|---:|---:|---:|---:|
| cycle/equal/1/64 | -18.15% | +22.18% | +3.78% | -5.12% | +1160.0 | 0 |
| cycle/equal/4/64 | -7.31% | +11.37% | +28.06% | +15.74% | +1158.0 | 1 |
| cycle/skewed/1/4096 | -7.29% | +7.86% | -5.22% | -4.82% | +1138.0 | 0 |
| cycle/skewed/4/4096 | +2.98% | +0.86% | -6.56% | -11.20% | +1145.5 | 5 |
| cycle/variable/1/4096 | -0.53% | +0.55% | -4.13% | -6.00% | +1117.5 | 3 |
| cycle/variable/4/4096 | +5.80% | -1.98% | -34.37% | -46.56% | +1376.0 | 4 |

## self / pr

| Cell: surface/op/callers/value B | Throughput Δ | CPU/unit Δ | P99 Δ | P99.9 Δ | PSS Δ KiB | Throughput better/6 |
|---|---:|---:|---:|---:|---:|---:|
| cycle/equal/1/64 | -0.08% | +0.09% | +0.00% | +1.48% | +4.0 | 2 |
| cycle/equal/4/64 | -1.87% | -0.81% | +0.00% | -2.75% | +18.0 | 2 |
| cycle/skewed/1/4096 | -0.19% | +0.19% | -3.06% | -2.33% | +66.5 | 2 |
| cycle/skewed/4/4096 | +0.58% | -0.20% | -0.73% | +3.62% | -6.5 | 3 |
| cycle/variable/1/4096 | +1.12% | -1.10% | -3.69% | +0.02% | +0.0 | 3 |
| cycle/variable/4/4096 | +0.38% | -3.02% | -7.34% | +20.64% | +141.5 | 3 |

