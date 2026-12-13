# A actual default release integration panel

All 180 frozen windows completed. Raw SHA256 `bc8c436a34be8c7fffe2fc303c2f390622649af21b2c5472af0b577c1cd51139`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| tcp get 16 callers / 64 B / P16 | aa self/parent | -1.12% | +0.41% | +0.43% | +9 | +4 |
| tcp get 16 callers / 64 B / P16 | ab candidate/parent | -0.51% | +0.68% | +0.72% | -93 | +0 |
| tcp get 16 callers / 64 B / P16 | ab parent/main | -36.87% ! | +59.17% ! | +59.17% ! | +7018 | +878 |
| tcp get 16 callers / 64 B / P16 | ab candidate/main | -36.21% ! | +59.68% ! | +59.38% ! | +7008 | +876 |
| tcp set 16 callers / 64 B / P16 | aa self/parent | +0.25% | -0.80% | -0.53% | -74 | -4 |
| tcp set 16 callers / 64 B / P16 | ab candidate/parent | -1.14% | +1.55% | +2.24% | +106 | +0 |
| tcp set 16 callers / 64 B / P16 | ab parent/main | -41.02% ! | +69.93% ! | +67.29% ! | +6758 | +866 |
| tcp set 16 callers / 64 B / P16 | ab candidate/main | -41.81% ! | +73.27% ! | +71.81% ! | +6867 | +868 |
| tcp mget 16 callers / 64 B / P16 | aa self/parent | +1.71% | -1.25% | -2.00% | +37 | -4 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/parent | +2.15% | -2.23% | -2.82% | +162 | +0 |
| tcp mget 16 callers / 64 B / P16 | ab parent/main | -38.93% ! | +65.71% ! | +60.75% ! | +7064 | +866 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/main | -38.30% ! | +63.31% ! | +60.12% ! | +7268 | +860 |
| tcp mix 16 callers / 64 B / P16 | aa self/parent | -0.28% | +0.17% | -0.15% | +47 | +2 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/parent | +0.04% | +0.55% | +0.65% | +124 | +0 |
| tcp mix 16 callers / 64 B / P16 | ab parent/main | -39.41% ! | +64.21% ! | +62.14% ! | +6994 | +870 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/main | -38.48% ! | +63.44% ! | +62.17% ! | +7164 | +870 |
| tcp get 4 callers / 64 B / P1 | aa self/parent | +1.54% | -1.61% | -3.92% | -11 | -2 |
| tcp get 4 callers / 64 B / P1 | ab candidate/parent | +1.36% | -0.67% | -5.52% | +260 | -2 |
| tcp get 4 callers / 64 B / P1 | ab parent/main | -12.31% ! | +19.33% ! | +13.12% ! | +6757 | +844 |
| tcp get 4 callers / 64 B / P1 | ab candidate/main | -10.71% ! | +18.11% ! | +8.10% ! | +6994 | +842 |
| tcp get 16 callers / 4096 B / P64 | aa self/parent | -0.04% | +0.01% | +0.22% | +32 | -44 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/parent | -0.27% | +0.42% | -3.98% | +192 | +88 |
| tcp get 16 callers / 4096 B / P64 | ab parent/main | -18.82% ! | +23.11% ! | +23.00% ! | +6612 | +632 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/main | -17.94% ! | +21.88% ! | +18.11% ! | +6779 | +796 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
