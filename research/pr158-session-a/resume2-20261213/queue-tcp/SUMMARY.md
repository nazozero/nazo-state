# A actual default release integration panel

All 180 frozen windows completed. Raw SHA256 `b6f995dfcc227f152c3d36ca6814e66b9969f03d42647f57639c6656f2f51720`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| tcp get 16 callers / 64 B / P16 | aa self/parent | -0.55% | +0.28% | +0.06% | -40 | -2 |
| tcp get 16 callers / 64 B / P16 | ab candidate/parent | +1.22% | -0.47% | -0.14% | +114 | -4 |
| tcp get 16 callers / 64 B / P16 | ab parent/main | -39.27% ! | +64.28% ! | +60.25% ! | +6973 | +870 |
| tcp get 16 callers / 64 B / P16 | ab candidate/main | -38.79% ! | +65.32% ! | +63.85% ! | +7120 | +868 |
| tcp set 16 callers / 64 B / P16 | aa self/parent | -0.52% | +0.49% | +0.04% | -52 | -4 |
| tcp set 16 callers / 64 B / P16 | ab candidate/parent | -0.89% | +0.84% | +0.25% | +25 | -4 |
| tcp set 16 callers / 64 B / P16 | ab parent/main | -42.61% ! | +77.25% ! | +76.50% ! | +6798 | +872 |
| tcp set 16 callers / 64 B / P16 | ab candidate/main | -43.56% ! | +78.07% ! | +78.40% ! | +6820 | +868 |
| tcp mget 16 callers / 64 B / P16 | aa self/parent | -0.11% | +0.57% | -1.01% | +111 | -4 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/parent | -2.03% | +0.89% | -0.04% | +88 | -4 |
| tcp mget 16 callers / 64 B / P16 | ab parent/main | -37.26% ! | +61.89% ! | +57.86% ! | +7198 | +866 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/main | -38.29% ! | +63.00% ! | +57.52% ! | +7255 | +862 |
| tcp mix 16 callers / 64 B / P16 | aa self/parent | +1.78% | -1.80% | -1.51% | -28 | -4 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/parent | +0.44% | +0.34% | -0.12% | +214 | +0 |
| tcp mix 16 callers / 64 B / P16 | ab parent/main | -41.13% ! | +70.04% ! | +69.75% ! | +7132 | +884 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/main | -40.74% ! | +70.61% ! | +69.19% ! | +7228 | +878 |
| tcp get 4 callers / 64 B / P1 | aa self/parent | +0.20% | +0.73% | +0.32% | -52 | +0 |
| tcp get 4 callers / 64 B / P1 | ab candidate/parent | -0.64% | +0.04% | +0.69% | +57 | +0 |
| tcp get 4 callers / 64 B / P1 | ab parent/main | -2.60% | +17.36% ! | +2.15% | +6792 | +842 |
| tcp get 4 callers / 64 B / P1 | ab candidate/main | -3.63% | +16.81% ! | +5.01% ! | +6948 | +842 |
| tcp get 16 callers / 4096 B / P64 | aa self/parent | -0.15% | +0.24% | -0.98% | -44 | -126 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/parent | +1.29% | -1.08% | -3.17% | +254 | +14 |
| tcp get 16 callers / 4096 B / P64 | ab parent/main | -15.15% ! | +17.92% ! | +14.96% ! | +6430 | +674 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/main | -14.56% ! | +17.30% ! | +11.12% ! | +6668 | +880 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
