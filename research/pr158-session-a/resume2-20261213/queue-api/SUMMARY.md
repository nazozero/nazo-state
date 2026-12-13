# A actual default release integration panel

All 354 frozen windows completed. Raw SHA256 `4fe5940b3e054c710a0237cc6c7098220074190a51d62d389d8a8245616b6db6`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| native get 4 callers / 64 B | aa self/parent | +0.63% | -1.27% | -3.02% | +20 | +0 |
| native get 4 callers / 64 B | ab candidate/parent | -0.07% | -3.08% | -4.72% | +6 | +0 |
| native get 4 callers / 64 B | ab parent/main | -3.55% | +5.09% ! | +10.69% | +1225 | +214 |
| native get 4 callers / 64 B | ab candidate/main | -3.71% | +1.21% | +8.14% | +1272 | +214 |
| native set 4 callers / 64 B | aa self/parent | +2.70% | -1.81% | -4.63% | +5 | +4 |
| native set 4 callers / 64 B | ab candidate/parent | -0.10% | -0.27% | -3.39% | -32 | +0 |
| native set 4 callers / 64 B | ab parent/main | +11.86% | -10.47% | -25.61% | +1320 | +212 |
| native set 4 callers / 64 B | ab candidate/main | +12.07% | -10.39% | -28.14% | +1307 | +212 |
| native mget 4 callers / 64 B | aa self/parent | -0.18% | +0.33% | +1.00% | +3 | -2 |
| native mget 4 callers / 64 B | ab candidate/parent | -0.98% | -0.34% | +0.90% | +39 | -2 |
| native mget 4 callers / 64 B | ab parent/main | -5.14% ! | +6.13% ! | -2.63% | +1297 | +210 |
| native mget 4 callers / 64 B | ab candidate/main | -6.91% ! | +7.57% ! | +0.18% | +1346 | +210 |
| native mix 4 callers / 64 B | aa self/parent | +4.29% | -3.47% | +0.21% | +18 | +2 |
| native mix 4 callers / 64 B | ab candidate/parent | +3.38% | -3.62% | -4.72% | +8 | +0 |
| native mix 4 callers / 64 B | ab parent/main | -0.60% | -0.04% | -4.83% | +1262 | +216 |
| native mix 4 callers / 64 B | ab candidate/main | +3.59% | -5.24% | -9.67% | +1282 | +214 |
| native varset 4 callers / 64 B | aa self/parent | +1.44% | -1.51% | -1.28% | +36 | +2 |
| native varset 4 callers / 64 B | ab candidate/parent | -2.73% | +1.59% | +3.45% | -22 | +2 |
| native varset 4 callers / 64 B | ab parent/main | -65.32% ! | +200.65% ! | +98.53% ! | +1282 | +212 |
| native varset 4 callers / 64 B | ab candidate/main | -67.07% ! | +201.66% ! | +109.00% ! | +1253 | +212 |
| native get 1 callers / 64 B | aa self/parent | -0.15% | +0.12% | -2.24% | +7 | -2 |
| native get 1 callers / 64 B | ab candidate/parent | -1.51% | +1.52% | +5.34% | +59 | +0 |
| native get 1 callers / 64 B | ab parent/main | -9.66% ! | +10.65% ! | +2.37% | +1241 | +210 |
| native get 1 callers / 64 B | ab candidate/main | -10.60% ! | +11.81% ! | +7.81% ! | +1305 | +212 |
| native set 1 callers / 64 B | aa self/parent | -5.91% | +6.01% | +1.64% | -30 | +0 |
| native set 1 callers / 64 B | ab candidate/parent | +1.40% | -1.41% | -2.33% | +10 | +0 |
| native set 1 callers / 64 B | ab parent/main | -15.44% ! | +18.28% ! | +7.77% | +1301 | +212 |
| native set 1 callers / 64 B | ab candidate/main | -10.05% ! | +11.30% ! | +7.03% | +1294 | +212 |
| commands get 4 callers / 64 B | aa self/parent | -2.49% | +3.04% | -0.88% | -66 | +0 |
| commands get 4 callers / 64 B | ab candidate/parent | +1.93% | -3.10% | +0.14% | -156 | -4 |
| commands set 4 callers / 64 B | aa self/parent | -0.13% | +0.65% | +0.36% | -56 | +0 |
| commands set 4 callers / 64 B | ab candidate/parent | -0.12% | -0.19% | -0.55% | +104 | +2 |
| commands mget 4 callers / 64 B | aa self/parent | -2.04% | +1.81% | +2.00% | -266 | +0 |
| commands mget 4 callers / 64 B | ab candidate/parent | -2.28% | +1.86% | +4.12% | +86 | +2 |
| commands mix 4 callers / 64 B | aa self/parent | -0.29% | +0.96% | +0.41% | +34 | +0 |
| commands mix 4 callers / 64 B | ab candidate/parent | +3.03% | -1.62% | -1.52% | +222 | -2 |
| commands get 1 callers / 64 B | aa self/parent | -0.30% | +0.29% | +0.42% | -186 | +0 |
| commands get 1 callers / 64 B | ab candidate/parent | +0.25% | -0.25% | -0.17% | -8 | +2 |
| commands set 1 callers / 64 B | aa self/parent | -0.86% | +0.87% | +1.02% | +94 | +0 |
| commands set 1 callers / 64 B | ab candidate/parent | +0.36% | -0.35% | -0.16% | -44 | +4 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
