# A actual default release integration panel

All 180 frozen windows completed. Raw SHA256 `472055d40f24cd823f46280dd74016c1417de898665317f7b3f6ea116fc6a8cd`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| tcp get 16 callers / 64 B / P16 | aa self/parent | +0.08% | -0.03% | -0.34% | +16 | +2 |
| tcp get 16 callers / 64 B / P16 | ab candidate/parent | -1.20% | +1.03% | +1.58% | +67 | +6 |
| tcp get 16 callers / 64 B / P16 | ab parent/main | -39.20% ! | +63.44% ! | +59.90% ! | +7019 | +868 |
| tcp get 16 callers / 64 B / P16 | ab candidate/main | -39.87% ! | +64.97% ! | +63.39% ! | +7158 | +872 |
| tcp set 16 callers / 64 B / P16 | aa self/parent | +0.05% | +0.17% | -0.06% | +208 | +4 |
| tcp set 16 callers / 64 B / P16 | ab candidate/parent | +11.20% | -9.43% | -9.01% | -19 | +8 |
| tcp set 16 callers / 64 B / P16 | ab parent/main | -48.22% ! | +95.27% ! | +89.98% ! | +7012 | +866 |
| tcp set 16 callers / 64 B / P16 | ab candidate/main | -43.14% ! | +77.59% ! | +72.58% ! | +6950 | +874 |
| tcp mget 16 callers / 64 B / P16 | aa self/parent | -0.30% | -0.27% | -0.52% | +114 | -2 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/parent | -1.47% | +1.82% | +2.21% | +404 | +6 |
| tcp mget 16 callers / 64 B / P16 | ab parent/main | -38.71% ! | +63.62% ! | +59.87% ! | +7064 | +864 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/main | -39.58% ! | +65.38% ! | +62.56% ! | +7362 | +874 |
| tcp mix 16 callers / 64 B / P16 | aa self/parent | +0.87% | -0.26% | -0.61% | +134 | +2 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/parent | +1.22% | -1.93% | -2.94% | +416 | +0 |
| tcp mix 16 callers / 64 B / P16 | ab parent/main | -42.30% ! | +73.07% ! | +69.67% ! | +7096 | +874 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/main | -41.61% ! | +70.12% ! | +64.51% ! | +7336 | +878 |
| tcp get 4 callers / 64 B / P1 | aa self/parent | +0.86% | -0.06% | +3.26% | +161 | +2 |
| tcp get 4 callers / 64 B / P1 | ab candidate/parent | -1.20% | +0.84% | +2.21% | -146 | +4 |
| tcp get 4 callers / 64 B / P1 | ab parent/main | +3.62% | +7.73% ! | -5.97% | +7223 | +844 |
| tcp get 4 callers / 64 B / P1 | ab candidate/main | +4.07% | +12.96% | -6.41% | +7052 | +848 |
| tcp get 16 callers / 4096 B / P64 | aa self/parent | -0.59% | +0.54% | -0.91% | +122 | +28 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/parent | +0.27% | +0.05% | -0.53% | +148 | -8 |
| tcp get 16 callers / 4096 B / P64 | ab parent/main | -25.09% ! | +33.68% ! | +28.82% ! | +6570 | +836 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/main | -24.52% ! | +33.37% ! | +27.44% ! | +6753 | +828 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
