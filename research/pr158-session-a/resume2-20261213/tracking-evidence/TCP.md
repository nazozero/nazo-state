# A actual default release integration panel

All 228 frozen windows completed. Raw SHA256 `1171a40b891c7314487e0ec18d4fbda9b57928a93bc7fbe533fd0d9b75298945`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| tcp get 16 callers / 64 B / P16 | aa self/parent | +0.24% | -0.49% | -0.46% | +122 | +0 |
| tcp get 16 callers / 64 B / P16 | ab candidate/parent | +0.04% | -0.02% | +0.34% | +0 | +6 |
| tcp get 16 callers / 64 B / P16 | ab parent/main | -36.78% ! | +57.80% ! | +55.91% ! | +7023 | +866 |
| tcp get 16 callers / 64 B / P16 | ab candidate/main | -36.49% ! | +58.11% ! | +55.91% ! | +7093 | +872 |
| tcp set 16 callers / 64 B / P16 | aa self/parent | -0.21% | +0.46% | +0.00% | -204 | +0 |
| tcp set 16 callers / 64 B / P16 | ab candidate/parent | +0.54% | -0.26% | -0.70% | -91 | +0 |
| tcp set 16 callers / 64 B / P16 | ab parent/main | -41.33% ! | +71.01% ! | +68.75% ! | +6875 | +872 |
| tcp set 16 callers / 64 B / P16 | ab candidate/main | -41.13% ! | +70.32% ! | +67.55% ! | +6810 | +874 |
| tcp mget 16 callers / 64 B / P16 | aa self/parent | +0.14% | +0.09% | +0.07% | -133 | +2 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/parent | +2.96% | -3.28% | -3.14% | +186 | +6 |
| tcp mget 16 callers / 64 B / P16 | ab parent/main | -38.51% ! | +65.32% ! | +60.64% ! | +7112 | +866 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/main | -36.63% ! | +59.70% ! | +55.34% ! | +7321 | +868 |
| tcp mix 16 callers / 64 B / P16 | aa self/parent | +0.65% | -0.04% | -0.00% | -76 | +0 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/parent | +1.34% | -1.45% | -0.46% | +185 | +4 |
| tcp mix 16 callers / 64 B / P16 | ab parent/main | -38.73% ! | +63.27% ! | +60.01% ! | +7051 | +872 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/main | -38.08% ! | +61.42% ! | +59.17% ! | +7280 | +876 |
| tcp get 4 callers / 64 B / P1 | aa self/parent | -2.22% | +1.03% | +0.99% | +92 | -2 |
| tcp get 4 callers / 64 B / P1 | ab candidate/parent | +1.31% | -0.51% | -0.69% | -146 | +6 |
| tcp get 4 callers / 64 B / P1 | ab parent/main | -13.66% ! | +20.61% ! | +2.36% | +7056 | +844 |
| tcp get 4 callers / 64 B / P1 | ab candidate/main | -12.92% ! | +20.00% ! | +3.97% | +6959 | +848 |
| tcp get 16 callers / 4096 B / P64 | aa self/parent | +0.55% | -0.56% | -0.14% | -86 | -4 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/parent | +1.14% | -1.15% | -1.29% | +162 | +12 |
| tcp get 16 callers / 4096 B / P64 | ab parent/main | -21.31% ! | +27.42% ! | +24.60% ! | +6604 | +878 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/main | -20.19% ! | +26.28% ! | +23.35% ! | +6686 | +918 |
| tcp get 16 callers / 64 B / P16 / after_tracking | aa self/parent | -0.37% | +0.40% | +0.48% | -96 | +0 |
| tcp get 16 callers / 64 B / P16 / after_tracking | ab candidate/parent | +0.29% | -0.02% | -0.46% | +132 | +2 |
| tcp get 16 callers / 64 B / P16 / tracking_active | aa self/parent | -0.43% | +0.23% | -0.13% | -492 | +2 |
| tcp get 16 callers / 64 B / P16 / tracking_active | ab candidate/parent | -1.13% | +0.29% | +0.10% | +112 | +2 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
