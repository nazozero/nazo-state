# A actual default release integration panel

All 228 frozen windows completed. Raw SHA256 `ed984518fdfa7bd7900a982f25e327317fc5ea341219df06ee42dce39f59402a`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| tcp get 16 callers / 64 B / P16 | aa self/parent | -0.26% | +0.28% | +0.11% | -2 | -2 |
| tcp get 16 callers / 64 B / P16 | ab candidate/parent | +1.96% | -1.52% | -1.08% | +73 | -4 |
| tcp get 16 callers / 64 B / P16 | ab parent/main | -38.11% ! | +60.88% ! | +58.78% ! | +7080 | +878 |
| tcp get 16 callers / 64 B / P16 | ab candidate/main | -36.80% ! | +58.37% ! | +57.49% ! | +7038 | +874 |
| tcp set 16 callers / 64 B / P16 | aa self/parent | -0.96% | +0.69% | +0.08% | -6 | +0 |
| tcp set 16 callers / 64 B / P16 | ab candidate/parent | +1.45% | -1.18% | -1.20% | +212 | +2 |
| tcp set 16 callers / 64 B / P16 | ab parent/main | -42.11% ! | +72.11% ! | +70.76% ! | +6692 | +872 |
| tcp set 16 callers / 64 B / P16 | ab candidate/main | -41.13% ! | +70.39% ! | +69.36% ! | +6925 | +868 |
| tcp mget 16 callers / 64 B / P16 | aa self/parent | -0.24% | -0.13% | -0.01% | -98 | -6 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/parent | +1.90% | -2.46% | -2.59% | +82 | +0 |
| tcp mget 16 callers / 64 B / P16 | ab parent/main | -39.39% ! | +66.22% ! | +61.93% ! | +7080 | +864 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/main | -38.12% ! | +61.86% ! | +57.62% ! | +7249 | +868 |
| tcp mix 16 callers / 64 B / P16 | aa self/parent | -0.24% | +0.08% | +0.05% | -126 | -4 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/parent | +1.62% | -1.64% | -1.39% | +148 | -2 |
| tcp mix 16 callers / 64 B / P16 | ab parent/main | -38.49% ! | +63.74% ! | +59.65% ! | +7184 | +874 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/main | -38.06% ! | +61.64% ! | +57.64% ! | +7271 | +874 |
| tcp get 4 callers / 64 B / P1 | aa self/parent | +0.09% | -0.54% | -0.63% | -321 | +0 |
| tcp get 4 callers / 64 B / P1 | ab candidate/parent | -0.13% | -1.05% | +1.44% | +354 | +0 |
| tcp get 4 callers / 64 B / P1 | ab parent/main | -8.01% ! | +17.50% ! | +1.78% | +6822 | +840 |
| tcp get 4 callers / 64 B / P1 | ab candidate/main | -8.20% ! | +15.83% ! | +0.33% | +7049 | +844 |
| tcp get 16 callers / 4096 B / P64 | aa self/parent | +0.82% | -1.24% | +0.26% | -294 | -6 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/parent | +1.95% | -1.99% | -3.87% | +173 | +70 |
| tcp get 16 callers / 4096 B / P64 | ab parent/main | -19.56% ! | +24.49% ! | +23.98% ! | +6612 | +814 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/main | -17.56% ! | +21.48% ! | +21.24% ! | +6761 | +846 |
| tcp get 16 callers / 64 B / P16 / after_tracking | aa self/parent | -0.60% | -0.14% | -0.61% | -69 | -2 |
| tcp get 16 callers / 64 B / P16 / after_tracking | ab candidate/parent | +0.75% | -1.48% | -1.43% | +136 | +0 |
| tcp get 16 callers / 64 B / P16 / tracking_active | aa self/parent | +0.15% | +0.10% | +0.24% | +154 | -6 |
| tcp get 16 callers / 64 B / P16 / tracking_active | ab candidate/parent | +2.99% | -3.39% | -3.49% | +460 | -2 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
