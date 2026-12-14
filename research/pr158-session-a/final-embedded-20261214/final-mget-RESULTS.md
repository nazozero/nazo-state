References: candidate=4ab8844f; pr=5e28b7b9 (H56 runtime, identical to07d release inputs); self=the same pr executable; main=6b95449d.

# A embedded default release acceptance measurements

48 verified windows; 2 cells × 6 rounds; paired ratio medians. All observations retained.

Cycle P99 samples one complete GETDEL/validate/drop/SET pair per 16 pairs; throughput counts pairs. Native/owners P99 samples one complete call per 16 calls. Commands/request P99 measures a batch of 16 commands; lifecycle P99 measures 16 complete connection lifecycles. No batch percentile is divided or relabeled as a call percentile.

Lifecycle throughput counts connections; retain executes 32 PING commands before dropping each connection. Process PSS/RSS includes drivers, values, sample arrays and linked code. It is not the engine's owned-allocation counter or process peak RSS.

## candidate / pr

| Cell: surface/op/callers/value B | Throughput Δ | CPU/unit Δ | P99 Δ | P99.9 Δ | PSS Δ KiB | Throughput better/6 |
|---|---:|---:|---:|---:|---:|---:|
| native/mget/1/64 | +2.70% | -2.62% | -11.69% | -12.45% | +48.0 | 5 |
| native/mget/4/64 | +1.52% | -1.39% | -1.84% | -2.84% | +27.5 | 5 |

## candidate / main

| Cell: surface/op/callers/value B | Throughput Δ | CPU/unit Δ | P99 Δ | P99.9 Δ | PSS Δ KiB | Throughput better/6 |
|---|---:|---:|---:|---:|---:|---:|
| native/mget/1/64 | -3.02% | +3.11% | -2.17% | -4.69% | +1178.0 | 1 |
| native/mget/4/64 | -2.89% | +3.23% | +0.00% | +0.00% | +1191.5 | 0 |

## self / pr

| Cell: surface/op/callers/value B | Throughput Δ | CPU/unit Δ | P99 Δ | P99.9 Δ | PSS Δ KiB | Throughput better/6 |
|---|---:|---:|---:|---:|---:|---:|
| native/mget/1/64 | +1.04% | -1.03% | -9.31% | -10.17% | +4.5 | 4 |
| native/mget/4/64 | -0.40% | +0.60% | +0.00% | +0.15% | +1.5 | 2 |

