# A actual default release integration panel

All 180 frozen windows completed. Raw SHA256 `5cadfb78d24cb469a2c9e6ae21d5b72a32bc63e606c2d61bf46807e3ecbd57dc`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| tcp get 16 callers / 64 B / P16 | aa self/parent | +8.48% | -5.29% | -13.23% | +802 | -2 |
| tcp get 16 callers / 64 B / P16 | ab candidate/parent | -15.49% | +16.70% | +29.81% | -666 | +0 |
| tcp get 16 callers / 64 B / P16 | ab parent/main | -5.69% | +21.17% | +6.11% | +8605 | +890 |
| tcp get 16 callers / 64 B / P16 | ab candidate/main | -8.86% | +29.47% | +3.24% | +7955 | +888 |
| tcp set 16 callers / 64 B / P16 | aa self/parent | +4.04% | +0.61% | -5.75% | +242 | +4 |
| tcp set 16 callers / 64 B / P16 | ab candidate/parent | -12.74% | +5.35% | +16.58% | -420 | +8 |
| tcp set 16 callers / 64 B / P16 | ab parent/main | -10.33% | +39.38% | +14.84% | +8287 | +886 |
| tcp set 16 callers / 64 B / P16 | ab candidate/main | -12.19% | +41.08% | +13.15% | +7825 | +900 |
| tcp mget 16 callers / 64 B / P16 | aa self/parent | +15.71% | -15.21% | -10.15% | -48 | -4 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/parent | +23.34% | -14.97% | -17.85% | -730 | +6 |
| tcp mget 16 callers / 64 B / P16 | ab parent/main | -22.44% ! | +58.46% ! | +46.84% | +8859 | +872 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/main | -31.84% | +69.61% ! | +33.89% | +8019 | +876 |
| tcp mix 16 callers / 64 B / P16 | aa self/parent | +2.51% | +1.97% | +5.94% | +258 | -2 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/parent | +19.87% | -12.38% | -25.33% | -640 | +0 |
| tcp mix 16 callers / 64 B / P16 | ab parent/main | -19.12% ! | +46.27% ! | +12.06% | +8697 | +894 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/main | -27.90% | +50.79% ! | +47.95% | +8231 | +902 |
| tcp get 4 callers / 64 B / P1 | aa self/parent | +15.86% | -11.08% | -18.92% | -128 | -2 |
| tcp get 4 callers / 64 B / P1 | ab candidate/parent | -16.49% | +24.20% | +10.30% | -742 | +4 |
| tcp get 4 callers / 64 B / P1 | ab parent/main | +17.37% | -1.75% | -13.33% | +8531 | +860 |
| tcp get 4 callers / 64 B / P1 | ab candidate/main | +3.06% | +8.66% | +6.26% | +7785 | +862 |
| tcp get 16 callers / 4096 B / P64 | aa self/parent | +46.08% | -35.25% | -32.62% | -130 | +14 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/parent | +30.82% | -11.36% | +39.25% | -306 | -116 |
| tcp get 16 callers / 4096 B / P64 | ab parent/main | -8.97% | +10.49% | +1.76% | +7997 | +914 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/main | -14.28% | +26.68% | +116.31% | +7631 | +810 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
