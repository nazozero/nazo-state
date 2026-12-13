# A actual default release integration panel

All 354 frozen windows completed. Raw SHA256 `b57a8ab994f1276da882ca470fe91189c32280acd99ed3463ef27db9b832a66b`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| native get 4 callers / 64 B | aa self/parent | +0.75% | -1.64% | -4.35% | +14 | +4 |
| native get 4 callers / 64 B | ab candidate/parent | -0.28% | +1.14% | +5.37% | -0 | +0 |
| native get 4 callers / 64 B | ab parent/main | -2.56% | +1.81% | +12.27% | +1288 | +212 |
| native get 4 callers / 64 B | ab candidate/main | -3.80% | +4.86% | +13.36% ! | +1286 | +212 |
| native set 4 callers / 64 B | aa self/parent | +2.88% | -3.20% | +0.05% | +66 | +2 |
| native set 4 callers / 64 B | ab candidate/parent | +0.82% | -2.45% | -1.72% | +25 | +0 |
| native set 4 callers / 64 B | ab parent/main | +8.99% | -4.51% | -24.02% | +1320 | +214 |
| native set 4 callers / 64 B | ab candidate/main | +9.19% | -5.13% | -24.37% | +1347 | +212 |
| native mget 4 callers / 64 B | aa self/parent | -1.05% | +0.09% | +1.81% | -27 | +0 |
| native mget 4 callers / 64 B | ab candidate/parent | +1.06% | -0.92% | -1.37% | -10 | +4 |
| native mget 4 callers / 64 B | ab parent/main | -9.79% ! | +9.88% ! | +8.49% ! | +1306 | +210 |
| native mget 4 callers / 64 B | ab candidate/main | -8.96% ! | +9.56% ! | +6.57% ! | +1302 | +210 |
| native mix 4 callers / 64 B | aa self/parent | -2.59% | +1.26% | -0.19% | +41 | -2 |
| native mix 4 callers / 64 B | ab candidate/parent | -2.00% | +1.45% | -0.96% | -86 | +2 |
| native mix 4 callers / 64 B | ab parent/main | +2.98% | -0.40% | -6.73% | +1342 | +206 |
| native mix 4 callers / 64 B | ab candidate/main | +2.64% | -1.17% | -8.07% | +1242 | +210 |
| native varset 4 callers / 64 B | aa self/parent | -0.36% | +1.32% | -2.17% | -18 | +0 |
| native varset 4 callers / 64 B | ab candidate/parent | -1.00% | +1.68% | +3.03% | +8 | +2 |
| native varset 4 callers / 64 B | ab parent/main | -50.89% ! | +109.28% ! | +49.17% ! | +1252 | +210 |
| native varset 4 callers / 64 B | ab candidate/main | -52.44% ! | +111.45% ! | +52.53% ! | +1253 | +214 |
| native get 1 callers / 64 B | aa self/parent | +1.00% | -1.00% | -8.19% | -60 | +0 |
| native get 1 callers / 64 B | ab candidate/parent | +1.00% | -0.99% | -6.26% | +3 | +2 |
| native get 1 callers / 64 B | ab parent/main | -6.82% ! | +7.32% ! | +9.19% ! | +1292 | +210 |
| native get 1 callers / 64 B | ab candidate/main | -5.30% ! | +5.60% ! | +1.91% | +1292 | +212 |
| native set 1 callers / 64 B | aa self/parent | -0.09% | +0.04% | -4.17% | +0 | +0 |
| native set 1 callers / 64 B | ab candidate/parent | -5.56% ! | +5.88% ! | +6.29% | -44 | +0 |
| native set 1 callers / 64 B | ab parent/main | -10.80% ! | +12.18% ! | +6.94% | +1318 | +212 |
| native set 1 callers / 64 B | ab candidate/main | -16.15% ! | +19.30% ! | +10.06% ! | +1256 | +212 |
| commands get 4 callers / 64 B | aa self/parent | +1.11% | -0.35% | -1.43% | -182 | +4 |
| commands get 4 callers / 64 B | ab candidate/parent | -1.68% | +1.98% | +0.69% | -190 | +4 |
| commands set 4 callers / 64 B | aa self/parent | -1.69% | +2.57% | +1.91% | -298 | -2 |
| commands set 4 callers / 64 B | ab candidate/parent | -2.21% | +1.00% | +3.36% | -200 | +0 |
| commands mget 4 callers / 64 B | aa self/parent | -1.78% | +3.44% | +2.20% | +24 | +0 |
| commands mget 4 callers / 64 B | ab candidate/parent | -2.32% | +1.63% | +0.64% | -154 | -2 |
| commands mix 4 callers / 64 B | aa self/parent | -2.02% | +1.74% | +1.78% | +100 | -4 |
| commands mix 4 callers / 64 B | ab candidate/parent | -1.99% | +1.21% | +1.55% | -179 | +0 |
| commands get 1 callers / 64 B | aa self/parent | +0.04% | -0.04% | -0.92% | +18 | +0 |
| commands get 1 callers / 64 B | ab candidate/parent | +1.10% | -1.09% | -0.97% | -124 | -4 |
| commands set 1 callers / 64 B | aa self/parent | +0.01% | -0.00% | +1.21% | +46 | +0 |
| commands set 1 callers / 64 B | ab candidate/parent | +0.72% | -0.71% | +9.73% ! | +64 | +0 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
