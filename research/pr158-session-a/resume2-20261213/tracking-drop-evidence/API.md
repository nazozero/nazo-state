# A actual default release integration panel

All 144 frozen windows completed. Raw SHA256 `f1ba94ebd0d0ad7eb1b7185e5ea1a06e6756630cb5e0e885fed2ea20cc6a97a8`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| commands get 4 callers / 64 B | aa self/parent | -2.19% | +0.42% | +0.35% | -122 | +4 |
| commands get 4 callers / 64 B | ab candidate/parent | +2.31% | -1.88% | -3.46% | -128 | +2 |
| commands set 4 callers / 64 B | aa self/parent | +0.17% | -0.44% | -0.17% | +24 | +2 |
| commands set 4 callers / 64 B | ab candidate/parent | +0.44% | -0.35% | -0.23% | -24 | +0 |
| commands mget 4 callers / 64 B | aa self/parent | -0.18% | -0.08% | -0.38% | -100 | +0 |
| commands mget 4 callers / 64 B | ab candidate/parent | -0.83% | +1.19% | +1.02% | +76 | +2 |
| commands mix 4 callers / 64 B | aa self/parent | +0.03% | +0.42% | +0.31% | +82 | +0 |
| commands mix 4 callers / 64 B | ab candidate/parent | +0.92% | -1.48% | -0.31% | -52 | +4 |
| commands get 1 callers / 64 B | aa self/parent | -1.50% | +1.55% | +2.52% | +236 | +2 |
| commands get 1 callers / 64 B | ab candidate/parent | +1.26% | -1.24% | +1.89% | -44 | -2 |
| commands set 1 callers / 64 B | aa self/parent | -2.04% | +2.10% | +0.41% | +14 | +0 |
| commands set 1 callers / 64 B | ab candidate/parent | +1.30% | -1.28% | +1.36% | +80 | +0 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
