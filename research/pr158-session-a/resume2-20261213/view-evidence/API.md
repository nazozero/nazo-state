# A actual default release integration panel

All 354 frozen windows completed. Raw SHA256 `985a033f8bec5a0a2c1ff565cb35438ff808524317978e0ca9e7a531e119839c`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| native get 4 callers / 64 B | aa self/parent | +0.74% | -1.01% | -9.08% | -10 | +0 |
| native get 4 callers / 64 B | ab candidate/parent | -1.82% | +2.45% | +6.61% | +2 | +0 |
| native get 4 callers / 64 B | ab parent/main | +0.96% | -1.62% | -1.92% | +1308 | +212 |
| native get 4 callers / 64 B | ab candidate/main | -1.87% | +0.94% | +2.15% | +1335 | +210 |
| native set 4 callers / 64 B | aa self/parent | -3.95% | +3.81% | +1.45% | -26 | -2 |
| native set 4 callers / 64 B | ab candidate/parent | +0.72% | -1.14% | +0.64% | -54 | -8 |
| native set 4 callers / 64 B | ab parent/main | +9.38% | -7.57% | -24.11% | +1348 | +214 |
| native set 4 callers / 64 B | ab candidate/main | +7.25% | -6.52% | -23.15% | +1312 | +206 |
| native mget 4 callers / 64 B | aa self/parent | -0.09% | -0.12% | -0.55% | +16 | +0 |
| native mget 4 callers / 64 B | ab candidate/parent | +5.33% | -4.96% | -2.24% | -7 | -6 |
| native mget 4 callers / 64 B | ab parent/main | -8.33% ! | +8.87% ! | +7.53% ! | +1329 | +216 |
| native mget 4 callers / 64 B | ab candidate/main | -4.47% | +3.81% | +5.30% ! | +1288 | +208 |
| native mix 4 callers / 64 B | aa self/parent | +1.21% | -1.18% | +0.63% | -7 | -2 |
| native mix 4 callers / 64 B | ab candidate/parent | +1.94% | -2.12% | +1.09% | +30 | -6 |
| native mix 4 callers / 64 B | ab parent/main | -0.78% | +0.78% | -6.97% | +1278 | +212 |
| native mix 4 callers / 64 B | ab candidate/main | +2.53% | -1.52% | -5.31% | +1306 | +206 |
| native varset 4 callers / 64 B | aa self/parent | -1.78% | +2.41% | -1.24% | +6 | +0 |
| native varset 4 callers / 64 B | ab candidate/parent | +1.04% | -2.40% | -2.38% | -2 | -6 |
| native varset 4 callers / 64 B | ab parent/main | -52.30% ! | +122.93% ! | +62.89% ! | +1291 | +210 |
| native varset 4 callers / 64 B | ab candidate/main | -52.61% ! | +111.89% ! | +60.56% ! | +1286 | +208 |
| native get 1 callers / 64 B | aa self/parent | +0.15% | -0.15% | -1.21% | -2 | +0 |
| native get 1 callers / 64 B | ab candidate/parent | +1.14% | -1.11% | -2.22% | +4 | +0 |
| native get 1 callers / 64 B | ab parent/main | -5.67% ! | +6.04% ! | +4.97% | +1302 | +208 |
| native get 1 callers / 64 B | ab candidate/main | -4.47% | +4.69% | +2.63% | +1304 | +208 |
| native set 1 callers / 64 B | aa self/parent | +1.01% | -1.00% | -2.52% | +34 | +2 |
| native set 1 callers / 64 B | ab candidate/parent | +3.09% | -2.97% | -6.53% | -40 | -4 |
| native set 1 callers / 64 B | ab parent/main | -10.10% ! | +11.26% ! | +16.39% ! | +1294 | +212 |
| native set 1 callers / 64 B | ab candidate/main | -7.35% ! | +7.93% ! | +13.40% ! | +1270 | +204 |
| commands get 4 callers / 64 B | aa self/parent | +0.14% | -0.88% | -0.38% | -103 | -4 |
| commands get 4 callers / 64 B | ab candidate/parent | +2.74% | -1.39% | -3.12% | +33 | +2 |
| commands set 4 callers / 64 B | aa self/parent | -0.24% | +1.58% | -0.30% | +73 | -4 |
| commands set 4 callers / 64 B | ab candidate/parent | -0.81% | +1.41% | +2.86% | +102 | -4 |
| commands mget 4 callers / 64 B | aa self/parent | -0.43% | +0.66% | -0.42% | -90 | +4 |
| commands mget 4 callers / 64 B | ab candidate/parent | +1.72% | -1.13% | -1.32% | -310 | +2 |
| commands mix 4 callers / 64 B | aa self/parent | -0.24% | -0.50% | +0.04% | +106 | -2 |
| commands mix 4 callers / 64 B | ab candidate/parent | +0.66% | +0.39% | +0.91% | +200 | +0 |
| commands get 1 callers / 64 B | aa self/parent | -0.01% | +0.01% | +0.07% | +113 | -2 |
| commands get 1 callers / 64 B | ab candidate/parent | +0.93% | -0.92% | -0.21% | +147 | +2 |
| commands set 1 callers / 64 B | aa self/parent | -0.15% | +0.15% | +0.38% | -44 | -2 |
| commands set 1 callers / 64 B | ab candidate/parent | -0.41% | +0.41% | +0.32% | -134 | +0 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
