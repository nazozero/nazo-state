# A actual default release integration panel

All 354 frozen windows completed. Raw SHA256 `72aa66ee32aa0ef2be1806b9aaa47f2e6771e97c4137251bd1d1a5a7b6045248`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| native get 4 callers / 64 B | aa self/parent | -1.38% | +0.67% | +7.14% | -3 | +0 |
| native get 4 callers / 64 B | ab candidate/parent | +2.49% | -1.66% | -6.43% | +28 | -2 |
| native get 4 callers / 64 B | ab parent/main | -1.59% | +2.92% | -3.33% | +1288 | +214 |
| native get 4 callers / 64 B | ab candidate/main | -0.59% | +0.01% | -9.67% | +1312 | +212 |
| native set 4 callers / 64 B | aa self/parent | +2.14% | -1.47% | +0.00% | -72 | -4 |
| native set 4 callers / 64 B | ab candidate/parent | +0.87% | +0.35% | +6.29% | +0 | +0 |
| native set 4 callers / 64 B | ab parent/main | -0.15% | -0.57% | -18.38% | +1288 | +210 |
| native set 4 callers / 64 B | ab candidate/main | -0.77% | +1.17% | -11.30% | +1294 | +212 |
| native mget 4 callers / 64 B | aa self/parent | +0.48% | +0.13% | +1.04% | +20 | -4 |
| native mget 4 callers / 64 B | ab candidate/parent | +0.29% | -0.57% | -0.11% | +6 | +4 |
| native mget 4 callers / 64 B | ab parent/main | -5.40% ! | +5.75% ! | +1.04% | +1302 | +208 |
| native mget 4 callers / 64 B | ab candidate/main | -5.13% ! | +4.98% | +1.19% | +1292 | +212 |
| native mix 4 callers / 64 B | aa self/parent | -0.07% | -0.33% | -0.31% | -19 | -2 |
| native mix 4 callers / 64 B | ab candidate/parent | -0.39% | -1.69% | -0.33% | -22 | +2 |
| native mix 4 callers / 64 B | ab parent/main | +0.83% | +0.32% | -6.05% | +1335 | +212 |
| native mix 4 callers / 64 B | ab candidate/main | +0.92% | -1.48% | -0.62% | +1316 | +216 |
| native varset 4 callers / 64 B | aa self/parent | -2.22% | -0.99% | +0.00% | -36 | +2 |
| native varset 4 callers / 64 B | ab candidate/parent | +0.64% | +1.41% | -0.18% | +7 | +2 |
| native varset 4 callers / 64 B | ab parent/main | -40.56% ! | +66.77% ! | +41.88% ! | +1356 | +212 |
| native varset 4 callers / 64 B | ab candidate/main | -39.59% ! | +66.30% ! | +39.36% ! | +1340 | +216 |
| native get 1 callers / 64 B | aa self/parent | +1.13% | -1.12% | -11.05% | +1 | -2 |
| native get 1 callers / 64 B | ab candidate/parent | +0.78% | -0.78% | -5.56% | +8 | +2 |
| native get 1 callers / 64 B | ab parent/main | -3.89% | +4.04% | -5.56% | +1306 | +212 |
| native get 1 callers / 64 B | ab candidate/main | -2.43% | +2.48% | -5.67% | +1301 | +212 |
| native set 1 callers / 64 B | aa self/parent | +1.53% | -1.51% | +0.00% | -31 | +0 |
| native set 1 callers / 64 B | ab candidate/parent | -0.64% | +0.65% | +0.00% | +16 | +0 |
| native set 1 callers / 64 B | ab parent/main | -7.64% | +8.29% | +0.71% | +1303 | +212 |
| native set 1 callers / 64 B | ab candidate/main | -6.30% ! | +6.76% ! | +0.71% | +1315 | +212 |
| commands get 4 callers / 64 B | aa self/parent | +1.61% | -0.15% | -0.90% | -102 | +0 |
| commands get 4 callers / 64 B | ab candidate/parent | +1.47% | -1.39% | -0.96% | -212 | +0 |
| commands set 4 callers / 64 B | aa self/parent | -0.49% | +0.78% | +0.54% | -56 | +0 |
| commands set 4 callers / 64 B | ab candidate/parent | +1.10% | -1.02% | -0.03% | +158 | -2 |
| commands mget 4 callers / 64 B | aa self/parent | +0.97% | -0.22% | -0.83% | +65 | +0 |
| commands mget 4 callers / 64 B | ab candidate/parent | -0.03% | -0.15% | +0.41% | -40 | -2 |
| commands mix 4 callers / 64 B | aa self/parent | +0.64% | -0.69% | -0.25% | +98 | +2 |
| commands mix 4 callers / 64 B | ab candidate/parent | +0.88% | -0.55% | -1.13% | -8 | -4 |
| commands get 1 callers / 64 B | aa self/parent | +0.34% | -0.34% | -0.92% | -162 | +0 |
| commands get 1 callers / 64 B | ab candidate/parent | +0.51% | -0.51% | +0.00% | +16 | +2 |
| commands set 1 callers / 64 B | aa self/parent | -0.28% | +0.28% | +0.04% | -81 | +0 |
| commands set 1 callers / 64 B | ab candidate/parent | +0.29% | -0.29% | +0.43% | +132 | +0 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
