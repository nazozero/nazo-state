# A actual default release integration panel

All 228 frozen windows completed. Raw SHA256 `287fb779c9566f9728e824b8390197d86a559bf5d042562ef94786c242c140f9`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| tcp get 16 callers / 64 B / P16 | aa self/parent | -1.18% | +0.03% | -0.72% | +52 | -4 |
| tcp get 16 callers / 64 B / P16 | ab candidate/parent | +2.33% | +3.80% | -2.45% | +294 | -4 |
| tcp get 16 callers / 64 B / P16 | ab parent/main | -49.12% ! | +98.73% ! | +95.86% ! | +6856 | +878 |
| tcp get 16 callers / 64 B / P16 | ab candidate/main | -47.28% ! | +103.84% ! | +87.43% ! | +7342 | +878 |
| tcp set 16 callers / 64 B / P16 | aa self/parent | -0.67% | -0.99% | -0.26% | -188 | +6 |
| tcp set 16 callers / 64 B / P16 | ab candidate/parent | +1.71% | -2.28% | -0.85% | +117 | +4 |
| tcp set 16 callers / 64 B / P16 | ab parent/main | -51.65% ! | +114.32% ! | +106.18% ! | +6792 | +868 |
| tcp set 16 callers / 64 B / P16 | ab candidate/main | -51.12% ! | +110.99% ! | +107.31% ! | +6936 | +872 |
| tcp mget 16 callers / 64 B / P16 | aa self/parent | +0.25% | +0.24% | -0.23% | -117 | +2 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/parent | +0.64% | -0.60% | +0.40% | -118 | +2 |
| tcp mget 16 callers / 64 B / P16 | ab parent/main | -33.39% ! | +47.63% ! | +49.63% ! | +7413 | +862 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/main | -33.36% ! | +46.67% ! | +46.16% ! | +7175 | +866 |
| tcp mix 16 callers / 64 B / P16 | aa self/parent | +0.22% | -1.78% | -0.14% | -105 | -2 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/parent | -1.48% | +0.33% | +0.19% | -4 | +4 |
| tcp mix 16 callers / 64 B / P16 | ab parent/main | -46.61% ! | +84.49% ! | +86.30% ! | +7255 | +878 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/main | -47.43% ! | +85.34% ! | +89.70% ! | +7212 | +878 |
| tcp get 4 callers / 64 B / P1 | aa self/parent | -4.37% | -3.80% | -0.89% | -100 | +2 |
| tcp get 4 callers / 64 B / P1 | ab candidate/parent | +0.92% | +3.18% | -4.57% | -21 | +4 |
| tcp get 4 callers / 64 B / P1 | ab parent/main | -2.39% | +15.08% ! | +12.94% ! | +7068 | +842 |
| tcp get 4 callers / 64 B / P1 | ab candidate/main | -2.13% | +22.84% ! | -2.56% | +7086 | +846 |
| tcp get 16 callers / 4096 B / P64 | aa self/parent | -4.56% | +0.36% | +5.93% | -8 | -24 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/parent | -2.51% | -0.13% | +7.23% ! | -134 | +24 |
| tcp get 16 callers / 4096 B / P64 | ab parent/main | -18.43% ! | +22.50% ! | +17.63% ! | +6772 | +778 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/main | -22.27% ! | +23.51% ! | +27.64% ! | +6660 | +718 |
| tcp get 16 callers / 64 B / P16 / after_control | aa self/parent | +1.40% | +0.67% | +1.01% | +10 | +2 |
| tcp get 16 callers / 64 B / P16 / after_control | ab candidate/parent | -2.93% | -0.05% | +2.19% | +180 | +8 |
| tcp get 16 callers / 64 B / P16 / pause_write | aa self/parent | +1.81% | +0.65% | -2.21% | +118 | +4 |
| tcp get 16 callers / 64 B / P16 / pause_write | ab candidate/parent | -1.30% | +0.92% | +2.52% | -5 | +4 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
