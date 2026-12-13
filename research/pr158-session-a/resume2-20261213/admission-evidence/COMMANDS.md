# A actual default release integration panel

All 144 frozen windows completed. Raw SHA256 `b6e59890821ca95c1647f91778458848a9db5ff60ff680324416c3ef55e661c1`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| commands get 4 callers / 64 B | aa self/parent | +1.15% | -0.49% | +3.61% | +118 | -2 |
| commands get 4 callers / 64 B | ab candidate/parent | +1.36% | -1.24% | +0.00% | +42 | +2 |
| commands set 4 callers / 64 B | aa self/parent | -0.83% | +0.57% | -0.03% | -60 | +0 |
| commands set 4 callers / 64 B | ab candidate/parent | -0.98% | +0.50% | -6.42% | -24 | +6 |
| commands mget 4 callers / 64 B | aa self/parent | -0.03% | -0.02% | -0.29% | +226 | +0 |
| commands mget 4 callers / 64 B | ab candidate/parent | +4.67% | -4.19% | -2.23% | +74 | +4 |
| commands mix 4 callers / 64 B | aa self/parent | -0.18% | +0.34% | +0.00% | -56 | +2 |
| commands mix 4 callers / 64 B | ab candidate/parent | +0.91% | -1.14% | -1.24% | -354 | +4 |
| commands get 1 callers / 64 B | aa self/parent | -1.11% | +1.13% | -0.63% | -194 | +2 |
| commands get 1 callers / 64 B | ab candidate/parent | +1.16% | -1.15% | +0.12% | -121 | +4 |
| commands set 1 callers / 64 B | aa self/parent | +0.47% | -0.45% | +1.45% | -10 | +0 |
| commands set 1 callers / 64 B | ab candidate/parent | +1.30% | -1.28% | -1.68% | -87 | +6 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
