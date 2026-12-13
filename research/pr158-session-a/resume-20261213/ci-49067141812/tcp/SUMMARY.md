# A actual default release integration panel

All 216 frozen windows completed. Raw SHA256 `2b9c5f752166b9aaf5008bd4fab4c31096cd4b12d15a24f3b8162e6edd56fc85`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| tcp get 16 callers / 64 B / P16 | aa self/parent | +0.35% | +0.57% | +0.03% | -128 | -6 |
| tcp get 16 callers / 64 B / P16 | ab candidate/parent | +2.75% | -0.55% | -5.08% | +1 | -18 |
| tcp get 16 callers / 64 B / P16 | ab parent/main | -35.95% ! | +53.16% ! | +56.36% ! | +7096 | +878 |
| tcp get 16 callers / 64 B / P16 | ab candidate/main | -34.37% ! | +52.82% ! | +52.95% ! | +7096 | +860 |
| tcp get 16 callers / 64 B / P16 | ab thread_only/parent | +0.19% | +0.32% | -0.09% | +50 | -12 |
| tcp get 16 callers / 64 B / P16 | ab candidate/thread_only | +1.75% | -0.82% | -5.25% | -75 | -10 |
| tcp set 16 callers / 64 B / P16 | aa self/parent | -0.26% | +0.26% | +0.50% | -38 | +2 |
| tcp set 16 callers / 64 B / P16 | ab candidate/parent | -0.12% | -0.06% | +0.36% | +254 | -10 |
| tcp set 16 callers / 64 B / P16 | ab parent/main | -39.53% ! | +64.62% ! | +66.13% ! | +6786 | +870 |
| tcp set 16 callers / 64 B / P16 | ab candidate/main | -39.39% ! | +63.87% ! | +67.00% ! | +6968 | +858 |
| tcp set 16 callers / 64 B / P16 | ab thread_only/parent | -2.55% | +2.14% | +2.13% | -103 | -8 |
| tcp set 16 callers / 64 B / P16 | ab candidate/thread_only | +1.86% | -1.89% | -1.48% | +202 | +0 |
| tcp mget 16 callers / 64 B / P16 | aa self/parent | -0.09% | +0.07% | -0.78% | -30 | -2 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/parent | +1.68% | -1.24% | -0.85% | -104 | -14 |
| tcp mget 16 callers / 64 B / P16 | ab parent/main | -37.72% ! | +60.15% ! | +54.70% ! | +7128 | +870 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/main | -35.91% ! | +56.12% ! | +52.22% ! | +7116 | +854 |
| tcp mget 16 callers / 64 B / P16 | ab thread_only/parent | +1.56% | -0.88% | -0.73% | -62 | -12 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/thread_only | -0.02% | +0.17% | +0.08% | -44 | -2 |
| tcp mix 16 callers / 64 B / P16 | aa self/parent | +0.42% | -0.49% | -0.66% | +2 | -10 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/parent | +1.93% | -1.38% | -1.83% | -89 | -10 |
| tcp mix 16 callers / 64 B / P16 | ab parent/main | -36.36% ! | +56.63% ! | +60.21% ! | +7234 | +874 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/main | -35.22% ! | +54.91% ! | +57.49% ! | +7117 | +862 |
| tcp mix 16 callers / 64 B / P16 | ab thread_only/parent | +0.86% | +0.03% | -0.31% | -162 | -10 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/thread_only | -0.10% | -0.55% | -0.73% | +70 | -2 |
| tcp get 4 callers / 64 B / P1 | aa self/parent | +0.18% | +0.01% | -3.37% | -58 | +2 |
| tcp get 4 callers / 64 B / P1 | ab candidate/parent | +1.71% | -1.89% | -1.58% | +81 | -12 |
| tcp get 4 callers / 64 B / P1 | ab parent/main | -5.65% ! | +11.29% ! | +0.00% | +6876 | +842 |
| tcp get 4 callers / 64 B / P1 | ab candidate/main | -3.90% | +9.18% ! | -2.18% | +6932 | +830 |
| tcp get 4 callers / 64 B / P1 | ab thread_only/parent | +0.60% | -1.42% | -3.01% | +294 | -12 |
| tcp get 4 callers / 64 B / P1 | ab candidate/thread_only | +1.10% | -0.57% | -0.96% | -203 | +0 |
| tcp get 16 callers / 4096 B / P64 | aa self/parent | -0.08% | -0.70% | +94.50% | +36 | -14 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/parent | +0.56% | -0.49% | -1.34% | +7 | +0 |
| tcp get 16 callers / 4096 B / P64 | ab parent/main | -18.16% ! | +22.40% ! | +20.05% | +6534 | +772 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/main | -17.71% ! | +21.18% ! | +14.69% | +6630 | +778 |
| tcp get 16 callers / 4096 B / P64 | ab thread_only/parent | +0.15% | -0.29% | +3.61% | +156 | -10 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/thread_only | +0.55% | -1.18% | -5.57% | -75 | +4 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
