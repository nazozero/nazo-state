# All-thread private allocation: first independent audit

The original run `48844910011` was audited once with the previously published frozen reader. It passed **138,117 assertions**, including all original source/compiler/ELF/process gates, **24 ledger passes, 16 complete trace windows, and 4 actual ELF bodies**. There were no failed/orphan commands or unknown profiles. This is private wrong-arity lifecycle evidence; `candidate_accepted=false` remains unchanged.

Full first report: `/workspace/scratch/024e410a9d99/g-results/ts-bind-first-use/outer-review-first.json`; SHA256 `ee1cb75eeaccab24712479331bf09f01ab833834380ea3858a82dd83c44438aa`. The original ZIPs were not reread to produce this summary.

## Actual paired changes

Every vector is candidate minus parent for pairs 0,1,2,3. Requested bytes include allocation and full requested realloc sizes; they are cumulative request volume, not physical memory. Current/peak below subtract the original epoch baseline. Because every observation had zero prior-epoch frees/resizes and zero observer allocations, these current/peak values equal epoch-new and non-observer epoch-new values in this specific dataset.

### full-service

| Phase | Allocation + realloc calls Δ | Requested bytes Δ | Current bytes Δ | Logical peak bytes Δ |
|---|---|---|---|---|
| before runtime | `0,0,0,0` | `0,0,0,0` | `0,0,0,0` | `0,0,0,0` |
| runtime constructed | `0,0,0,0` | `-8,-8,-8,-8` | `-8,-8,-8,-8` | `-8,-8,-8,-8` |
| bound, no queue | `-1,-1,-1,-1` | `-40,-40,-40,-40` | `-40,-40,-40,-40` | `-40,-40,-40,-40` |
| four workers at entry | `-2,-1,0,-1` | `-128,-80,-32,-80` | `-128,-80,-32,-80` | `-128,-80,-32,-80` |
| callbacks complete, retained | `-2,-1,0,-1` | `-128,-80,-32,-80` | `-128,-80,-32,-80` | `-107,-58,-24,-101` |
| replies delivered, tasks released | `-3,-1,0,-2` | `-176,-80,-32,-128` | `-176,-80,-32,-128` | `-117,-58,-24,-101` |
| owners dropped, four TIDs gone | `-3,-1,0,-2` | `-176,-80,-32,-128` | `0,0,0,0` | `-117,-58,-24,-101` |

### timeseries-only

| Phase | Allocation + realloc calls Δ | Requested bytes Δ | Current bytes Δ | Logical peak bytes Δ |
|---|---|---|---|---|
| before runtime | `0,0,0,0` | `0,0,0,0` | `0,0,0,0` | `0,0,0,0` |
| runtime constructed | `0,0,0,0` | `-8,-8,-8,-8` | `-8,-8,-8,-8` | `-8,-8,-8,-8` |
| bound, no queue | `-1,-1,-1,-1` | `-40,-40,-40,-40` | `-40,-40,-40,-40` | `-40,-40,-40,-40` |
| four workers at entry | `-1,-1,-1,-3` | `-80,-80,-80,-176` | `-80,-80,-80,-176` | `-80,-80,-32,-128` |
| callbacks complete, retained | `-1,-1,-1,-3` | `-80,-80,-80,-176` | `-80,-80,-80,-176` | `-80,-80,-101,-190` |
| replies delivered, tasks released | `0,-1,0,-3` | `-32,-80,-32,-176` | `-32,-80,-32,-224` | `-70,-80,-101,-190` |
| owners dropped, four TIDs gone | `0,-1,0,-3` | `-32,-80,-32,-176` | `0,0,0,0` | `-70,-80,-101,-190` |

## Local growth and complete residuals

- The actual receiver payload grows **24 → 48 bytes**, with alignment 8. It is allocated once inside lazy queue initialization; four workers share that one Arc. It must not be multiplied by four.
- The source-level fixed payload model is Coordinator −8, removed bind closure −32, single receiver +24, and four removed fat execute captures −4×16: total −80 bytes. This explains structure, not the variable event-to-callsite assignment. The observed 48-byte variations remain unassigned.
- Full-service pairs 0,1,2 have **peak_live_slots +1** from the callbacks-retained phase onward; pair3 has −4. These positive count differences are retained despite lower byte peaks.
- Timeseries-only pair3 has **dealloc_calls +1 / freed_bytes +48** at replies-delivered. It is not relabeled as an allocation-byte increase.
- Every full-service arm ends with **4 epoch-new non-observer allocations totaling280 bytes**, shapes8/16/64/192. Every timeseries-only arm ends with **3 totaling88 bytes**, shapes8/16/64. Parent and candidate shapes/bytes match in every pair; final residual is not zero. There is no TID/callsite label proving these are product leaks or fixture/std caches.
- All16 worker-exit guards completed; all four original TIDs were gone per source-bound original fixture. This is stronger than only observing Weak expiry, and is not a claim that every allocation in the whole test process was released.

## Scope of the evidence

The new seven-phase trace has no caller-only subdivision. The earlier separately reviewed caller experiment reported bind1call/32B→0/0, first dispatch30calls/11375B→30/11335B, and unchanged warm7calls/247B. Its source-equivalent old candidate8ca and study7c6 remain explicitly identified; those data are not substituted into these new seven phases.

Each observation declares 6,827,441 bytes of known v2 non-TLS instrument payload: static ledger5,243,176, lock1, trace capacity1,572,864, initial-inventory capacity11,400. Observer TLS payload is1byte per initialized thread; its total extent and inherited caller-counter TLS runtime overhead are unknown. These are requested/static payload declarations, not physical RSS/PSS or thread-stack accounting.

The frozen quantitative resource gate was none. The actual layout invariants all passed, and the paired requested/current/peak-byte and total allocation+reallocation-call metrics show no increase in this narrow facet. The receiver growth and peak-slot positives are still findings; no new threshold, causal explanation for the variable48-byte events, hot/cold/performance acceptance or automatic adoption is introduced.

## Files for persistence

- `outer-first-summary.json`: all seven phase parent/candidate values and exact per-pair deltas, all positive raw counter rows, final residual shapes, and source/identity boundaries.
- `outer-review-first-launch.json`, `outer-review-first-completion.json`, `outer-review-first.log`: original first audit command, timing and exit.
- `outer-review-first.json`: complete original independent report remains external; it is reproducible from the two original artifacts and published auditor without uploading those artifacts again.
