# A actual default release integration panel

All 180 frozen windows completed. Raw SHA256 `63915ce5968a102c0759a6c66d9805313386b04b50e8294661cdf3be13b4d080`.

Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.

| Surface / operation | Comparison | QPS | CPU/op | P99 | PSS KiB Δ | PSS anon KiB Δ |
|---|---|---:|---:|---:|---:|---:|
| tcp get 16 callers / 64 B / P16 | aa self/parent | -0.83% | -0.56% | +1.04% | +90 | +4 |
| tcp get 16 callers / 64 B / P16 | ab candidate/parent | -2.95% | +0.76% | +3.16% | -2 | +6 |
| tcp get 16 callers / 64 B / P16 | ab parent/main | -45.64% ! | +86.58% ! | +83.27% ! | +7056 | +876 |
| tcp get 16 callers / 64 B / P16 | ab candidate/main | -47.99% ! | +82.74% ! | +94.14% ! | +7042 | +882 |
| tcp set 16 callers / 64 B / P16 | aa self/parent | +0.46% | -0.69% | -0.23% | +80 | +4 |
| tcp set 16 callers / 64 B / P16 | ab candidate/parent | -0.86% | +0.42% | -0.47% | -20 | +6 |
| tcp set 16 callers / 64 B / P16 | ab parent/main | -50.49% ! | +106.00% ! | +117.18% ! | +6860 | +866 |
| tcp set 16 callers / 64 B / P16 | ab candidate/main | -51.33% ! | +108.23% ! | +107.10% ! | +6986 | +872 |
| tcp mget 16 callers / 64 B / P16 | aa self/parent | +0.25% | -2.38% | -1.50% | -52 | +10 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/parent | +1.38% | +0.01% | -1.36% | +169 | +4 |
| tcp mget 16 callers / 64 B / P16 | ab parent/main | -30.85% ! | +43.41% ! | +41.22% ! | +7239 | +864 |
| tcp mget 16 callers / 64 B / P16 | ab candidate/main | -30.36% ! | +42.32% ! | +40.09% ! | +7278 | +870 |
| tcp mix 16 callers / 64 B / P16 | aa self/parent | +1.20% | -0.07% | -0.13% | -114 | +4 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/parent | +2.83% | -1.75% | -1.71% | -64 | +2 |
| tcp mix 16 callers / 64 B / P16 | ab parent/main | -46.33% ! | +86.83% ! | +87.85% ! | +7145 | +874 |
| tcp mix 16 callers / 64 B / P16 | ab candidate/main | -45.30% ! | +83.52% ! | +84.08% ! | +7140 | +872 |
| tcp get 4 callers / 64 B / P1 | aa self/parent | +3.18% | -1.24% | +4.42% | +50 | -2 |
| tcp get 4 callers / 64 B / P1 | ab candidate/parent | +4.75% | -0.46% | +6.23% | +138 | +8 |
| tcp get 4 callers / 64 B / P1 | ab parent/main | -19.08% ! | +19.11% ! | +14.28% ! | +6956 | +838 |
| tcp get 4 callers / 64 B / P1 | ab candidate/main | -19.70% | +25.06% ! | +20.76% | +7055 | +846 |
| tcp get 16 callers / 4096 B / P64 | aa self/parent | +0.48% | +1.11% | -1.10% | +154 | +2 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/parent | -4.00% | -2.23% | +3.41% | +55 | +16 |
| tcp get 16 callers / 4096 B / P64 | ab parent/main | -11.08% ! | +24.06% ! | +8.92% ! | +6452 | +828 |
| tcp get 16 callers / 4096 B / P64 | ab candidate/main | -16.48% ! | +20.40% ! | +17.71% ! | +6564 | +856 |

An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.

## Scope and limitations

- Six fixed-work balanced rounds; medians/signs, not a confidence claim.
- TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.
- Native/Commands PSS includes the identical harness and its preallocated latency buffer.
- Actual main default has fewer capabilities; parent and candidate retain the full default.
- Only Memory performance is measured here. Write/Sync correctness is separate.
- AA exposes host variation; it is never subtracted from measured differences.
