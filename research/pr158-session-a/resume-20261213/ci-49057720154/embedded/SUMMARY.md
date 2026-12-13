# A actual default release integration panel

All 354 frozen windows completed. Raw SHA256 `d9698c96f43c0b731b64f4b29020405394011b95ae77c8dadf42d062863ddb79`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| native get 4 callers / 64 B | aa self/parent | +3.47% | -4.09% | -0.26% | -20 | -4 |
| native get 4 callers / 64 B | ab candidate/parent | +0.27% | +0.94% | +3.71% | -16 | -4 |
| native get 4 callers / 64 B | ab parent/main | -0.30% | +0.05% | +14.70% ! | +1322 | +212 |
| native get 4 callers / 64 B | ab candidate/main | -3.09% | +2.06% | +13.83% | +1303 | +212 |
| native set 4 callers / 64 B | aa self/parent | +2.91% | -1.74% | -2.64% | +56 | +4 |
| native set 4 callers / 64 B | ab candidate/parent | +130.21% | -55.79% | -44.99% | -25 | -14 |
| native set 4 callers / 64 B | ab parent/main | -50.89% ! | +106.45% ! | +39.77% ! | +1320 | +232 |
| native set 4 callers / 64 B | ab candidate/main | +11.11% | -10.28% | -22.73% | +1314 | +218 |
| native mget 4 callers / 64 B | aa self/parent | -1.57% | +1.73% | +2.04% | +16 | -2 |
| native mget 4 callers / 64 B | ab candidate/parent | -1.10% | +2.61% | +3.97% | -18 | +0 |
| native mget 4 callers / 64 B | ab parent/main | -6.54% ! | +6.22% ! | +2.15% | +1280 | +212 |
| native mget 4 callers / 64 B | ab candidate/main | -7.65% ! | +9.93% ! | +6.27% ! | +1288 | +212 |
| native mix 4 callers / 64 B | aa self/parent | -2.15% | +2.09% | +4.20% | -38 | +2 |
| native mix 4 callers / 64 B | ab candidate/parent | +35.07% | -26.47% | -34.43% | -62 | -18 |
| native mix 4 callers / 64 B | ab parent/main | -24.69% ! | +39.07% ! | +38.84% ! | +1380 | +230 |
| native mix 4 callers / 64 B | ab candidate/main | -0.00% | +4.55% | -8.60% | +1296 | +210 |
| native varset 4 callers / 64 B | aa self/parent | -1.66% | +3.67% | +0.47% | -74 | +0 |
| native varset 4 callers / 64 B | ab candidate/parent | +9.83% | -8.78% | +1.15% | -99 | -22 |
| native varset 4 callers / 64 B | ab parent/main | -65.94% ! | +204.14% ! | +89.13% ! | +1362 | +232 |
| native varset 4 callers / 64 B | ab candidate/main | -62.13% ! | +174.70% ! | +94.75% ! | +1278 | +210 |
| native get 1 callers / 64 B | aa self/parent | +2.60% | -2.46% | -3.43% | -6 | +0 |
| native get 1 callers / 64 B | ab candidate/parent | -3.74% | +3.91% | -1.44% | -54 | +2 |
| native get 1 callers / 64 B | ab parent/main | -3.36% | +3.46% | +0.72% | +1343 | +212 |
| native get 1 callers / 64 B | ab candidate/main | -6.74% ! | +7.22% ! | +0.04% | +1282 | +212 |
| native set 1 callers / 64 B | aa self/parent | -0.11% | +0.12% | +1.40% | -19 | +0 |
| native set 1 callers / 64 B | ab candidate/parent | +126.65% | -55.91% | -36.38% | -62 | -4 |
| native set 1 callers / 64 B | ab parent/main | -60.16% ! | +151.03% ! | +74.55% ! | +1319 | +216 |
| native set 1 callers / 64 B | ab candidate/main | -10.17% ! | +11.28% ! | +6.67% | +1240 | +212 |
| commands get 4 callers / 64 B | aa self/parent | +0.09% | +0.10% | -0.57% | -218 | +0 |
| commands get 4 callers / 64 B | ab candidate/parent | +6.27% | -5.04% | -12.73% | -98 | -4 |
| commands set 4 callers / 64 B | aa self/parent | +0.51% | -0.48% | -7.96% | -257 | +4 |
| commands set 4 callers / 64 B | ab candidate/parent | +51.25% | -29.79% | -69.99% | -223 | +0 |
| commands mget 4 callers / 64 B | aa self/parent | +3.99% | -2.39% | -4.43% | -45 | +14 |
| commands mget 4 callers / 64 B | ab candidate/parent | +101.63% | -40.07% | -81.45% | -164 | -46 |
| commands mix 4 callers / 64 B | aa self/parent | +0.44% | +1.08% | -1.29% | +178 | +0 |
| commands mix 4 callers / 64 B | ab candidate/parent | +20.07% | -15.88% | -34.39% | +80 | -4 |
| commands get 1 callers / 64 B | aa self/parent | +0.20% | -0.20% | -0.50% | +74 | +0 |
| commands get 1 callers / 64 B | ab candidate/parent | +3.03% | -2.94% | -3.80% | +344 | -4 |
| commands set 1 callers / 64 B | aa self/parent | -0.03% | +0.09% | -0.14% | +204 | +0 |
| commands set 1 callers / 64 B | ab candidate/parent | +11.51% | -10.32% | -11.18% | +58 | +0 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
