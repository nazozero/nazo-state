# Final numerical and claim review

**Result: passed for the exact document hashes below.** Independent final review
by the `prior_art_cost` agent, 2026-11-29. No report correction was necessary.
No benchmark, build, or executable run was performed for this review.

## Reviewed files

Paths are relative to `research/minimum-coordination`.

| Document | SHA-256 |
| --- | --- |
| `REPORT.zh_CN.md` | `7e051f302ed1853ccebb61bde07e14273a0d193dc63026a8fa8f5c342d85782e` |
| `F_HANDOFF.md` | `47988ecd743fa700366eaad61830ed783acb2fcb784a30ae1b01deff4f9c40ad` |
| `MEASUREMENTS.md` | `4363d9e906b0bcf03ff68df3f7729cddbe96ef4aa16b40625cf9dd31d958d398` |

Packaging normalization removed exactly one extra newline at the end of
`MEASUREMENTS.md`. SHA-256 of the current bytes plus `b'\n'` equals the originally
reviewed `0cfb26c608da7e1e3f82b2c2d9a33a802177aa3a5f9951169e3a4fb78ec85655`.
No table, number, or wording changed; the other two reviewed documents are unchanged.

Evidence binding:

- `results/campaign/summary.json`:
  `5f34cbf401900c8213262bdfd33b53c015b66572e4fe50c0949456359f118c80`.
- `review/CAMPAIGN_AUDIT.json`:
  `96c509f714864aaf78017a12de0b11efcc89271630f30e2a94e518af69711a67`.
- `adoption/VALIDATION.json`:
  `6db8ae54169a749f9fb8e18c5c9797d85042a2810b8bcff0ffa3d663fbb2027b`.
- Final adoption patch:
  `ba6d2eaa5b5feb7759dd0030bb2d522154a5686ab7d78480d017f6c7b94aa810`.

The summary still matches the prior independent audit, every campaign source
still matches the frozen R1 receipt (`5caadf003f938fecbd262fdb0e618f2c823fde15`),
and the final patch/tests still match the adoption validation hashes.

## Numerical checks

- Parsed every measurement table against the independently audited summary:
  **130 data rows, 650 printed metric cells, zero differences** at the stated
  display precision. All condition/backend/pass combinations are present once.
- Matched all **28 workload metadata lines** to PLAN: threads, mix, key count,
  payload bytes, operation/pattern, and per-worker operation counts.
- Checked the report and handoff's **24 numerical table rows / 64 metric cells**,
  plus **17 narrative values, percentages, or memory deltas** against the same
  summary. No discrepancy found.
- Recomputed **258,000,000** completed operations across both passes and
  **56,760,000** latency observations from the run schedule/PLAN.
- Cross-checked the 65,499/36,498 large-table write footprints with the retained
  trace review, and the initial 45 tests, control 14/10 tests, four compile-fail
  tests, and final four targeted tests with their distinct validation receipts.
  This was a record check, not another dynamic test run or trace replay.
- Confirmed the adverse Stack hot-pair medians (0.473 versus 0.798 M/s;
  2704.5 versus 1617.8 CPU ns/op), 40.7% throughput decrease and 67.2% CPU increase.
  Full ranges and the fast Baseline repeat are retained.
- Confirmed Inline hot90's simultaneous 15.1% throughput and 15.9% CPU increases;
  hot50's 37.9% throughput decrease / 182.4% CPU increase; hot-write's 12.5%
  throughput decrease / 68.1% CPU increase. Favorable read-heavy observations
  are also retained.
- Fair hot-pair completion-time ratios are indeed closer to one in the archived
  data. The text correctly does not equate that observation with lower absolute
  tail latency, bounded starvation, or a general fairness guarantee.

## Claim and scope checks

The documents distinguish the final two-method, 8-insertion/4-deletion Drop patch
from the initial measured Stack bundle. They make **no throughput, CPU, or P99.9
claim for the final adoption expression**, whose validation is targeted
correctness/critical-section testing. Initial broader test counts are identified
separately. Rejected-candidate Drop is not generalized to staged-value cleanup
after a later encoding/commit failure.

The updated DurableStore paragraph correctly discloses that the existing final
health check now precedes rejected Drop, widening the interval in which another
writer may fail. The patch does not remove a health check or acknowledge an
unsynced mutation. The impossibility statement is appropriately limited to a
conflicting writer required to synchronously return an object whose relevant
borrow may remain paused.

Mechanism claims are tied to actual source/ELF evidence: central reader RMWs,
distributed announcements, writer scans, and the guard allocation deletion.
There is no asserted PMU/coherence measurement, unique causal attribution for
Stack's regression, or claim that fewer allocations universally improve speed.
The 64(S+1)P slot calculation matches the padded slot and registry structure.

Finite completed-work medians are explicitly separated from steady-state or
open-arrival service capacity. The report/handoff preserve three-repeat ranges,
5.187 ms minimum phase, 30.68% maximum start-lag share, worker completion effects,
and the small hot99 write-tail count. Latency uses a separate fully timed pass;
its quantiles are per-run statistics, not a pooled distribution or confidence
interval. No guaranteed service tail or universal backend superiority is claimed.

Lifecycle/CPU and memory scopes are properly qualified. Process RSS/PSS are not
coordination-only bytes, and full engine lifecycle excludes oracle/report work.
Source/ELF arithmetic audits are not represented as independent reexecution of
258M operations or external third-party certification. The Kevy/Redis/Valkey
engine-level goal remains explicitly unproved.

This receipt applies to the listed bytes. Later substantive edits require a
diff reread and updated hashes; it does not certify future versions by filename.
