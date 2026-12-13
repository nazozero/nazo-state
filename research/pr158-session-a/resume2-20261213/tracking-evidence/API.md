# A actual default release integration panel

All 144 frozen windows completed. Raw SHA256 `b201f74860c3d5f696cdfbf79d4441f86dc2247e01a4d5172c9e6c210feface9`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| commands get 4 callers / 64 B | aa self/parent | -0.01% | -0.86% | +1.30% | +170 | +4 |
| commands get 4 callers / 64 B | ab candidate/parent | -3.62% | +4.30% | +0.76% | +218 | +4 |
| commands set 4 callers / 64 B | aa self/parent | -1.66% | -1.09% | -2.46% | +130 | +2 |
| commands set 4 callers / 64 B | ab candidate/parent | +2.14% | -2.98% | -2.76% | +182 | +0 |
| commands mget 4 callers / 64 B | aa self/parent | -1.51% | +1.65% | +1.15% | +38 | -4 |
| commands mget 4 callers / 64 B | ab candidate/parent | -0.49% | +0.11% | +0.96% | +130 | +2 |
| commands mix 4 callers / 64 B | aa self/parent | +0.67% | -0.67% | -1.98% | -82 | +0 |
| commands mix 4 callers / 64 B | ab candidate/parent | +1.31% | -1.59% | -0.91% | +82 | -4 |
| commands get 1 callers / 64 B | aa self/parent | -0.19% | +0.20% | +0.18% | -96 | +0 |
| commands get 1 callers / 64 B | ab candidate/parent | +0.48% | -0.47% | -0.35% | +83 | +0 |
| commands set 1 callers / 64 B | aa self/parent | +0.13% | -0.13% | -0.16% | +163 | +0 |
| commands set 1 callers / 64 B | ab candidate/parent | +0.56% | -0.55% | -0.87% | +110 | +0 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
