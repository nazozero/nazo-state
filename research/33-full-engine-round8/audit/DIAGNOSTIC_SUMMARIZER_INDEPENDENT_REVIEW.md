# Independent review of the complete diagnostic summarizer

**Static review passes** for `summarize_diagnostics.py` SHA-256
`40e97b998590b4bc1861946f842a37248769c4f556f5a5b867c09601717bbc54`.
Reviewer: `full_harness`; the reviewer did not author or edit this summarizer,
execute any workload, or read a formal measurement record during this review.

One gate-order issue was found in the initially prepared `1715f003…` version:
the script required both audit files to exist, but could read the original
34-process archive before determining that the scheduler audit had passed. The
author added `preflight_audit` and now eagerly validates **both** complete audits
before calling either raw-archive reader. This closes the identified issue
without changing the CLI or metric definitions. Both audit files remain checked
for unchanged bytes across the summary operation.

## Verified boundaries

| Concern | Static finding |
|---|---|
| Different candidate meanings | Original34 maps `candidate` to C1 retirement. Scheduler16 maps `retirement` to C1 and `candidate` to C2 retirement plus normal reverse release. The separate ELF/PLAN identities remain visible; no cross-ELF performance ratio is produced. |
| Archive/audit connection | Requires the exact reviewed auditor source SHA, passed independent status, expected count and operation total, PLAN and ELF hashes, observation count, unchanged campaign receipt and gzip SHA. Every decoded raw line is connected to the audit's ordered ID/case/backend, its exact stdout SHA and the final raw-stream hash. |
| Whole predefined surface | Requires all 34 original and 16 scheduler records. Their passed audits already establish exact frozen arguments and all worker counts. All 100 role entries and all 128 scheduler worker observations remain represented. |
| Missing callback stages | Bytes SET preserves null pre/callback/post totals and fractions while retaining wall and CPU observations. Unavailable stages cannot enter an arithmetic stage sum. |
| Empty role versus zero | Empty roles retain zero aggregate sums but null means/ranks and no slowest operation. A measured zero scheduler delta remains a zero; an unavailable scheduler observation remains null. |
| Actual joint composition | Top64 composition uses stage sums divided by the wall sum of that same retained set. The slowest record retains its actual five associated values. The script checks individual stage conservation and audited joint totals/counts; it never adds marginal percentiles. |
| Worker identity | Raw/audited worker pairs must agree on thread, CPU, scheduler status and delta before being combined. Raw cumulative snapshots, errors, read brackets and CPU-window fields remain in JSON. |
| Incomplete cohort | Any unavailable worker makes that process's entire scheduler sum null. Available, zero-delta and positive-delta worker counts remain separate. No partial sum is mislabeled as a full eight-worker aggregate. |
| Counter normalization | Runtime/runqueue values per completed operation are explicitly worker-nanosecond normalizations of aggregate counters. They are not measured operation waits or allocations to read/write roles. |
| Causal limits | No wall/CPU/runqueue blocked-time residual is emitted. No stage P99 addition, per-tail scheduler assignment, lock park/wake count, cache-coherence measurement or normal-performance adoption conclusion is calculated. |

The script uses the common lock and CPU 0 for the completed-data read. It retains
the full raw source bindings and includes actual retained top64 samples rather
than only displaying selected favorable summaries. Successful output starts
with an empty `mechanism_interpretation` list, leaving evidence-based mechanism
assessment to the subsequent human/agent review instead of manufacturing a
causal conclusion.

The seven author synthetic fixtures cover actual joint weighting, missing
callback stages, empty roles, valid zero scheduler deltas, unavailable cohort
totals and distinct candidate labels. This independent review checked their
source and the final control flow; it did not repeat their execution or substitute
them for the future complete-data audit.

Remaining limits follow the instruments: systematic 1/1024 sampling can alias
the role/key schedule; all sampled roles remain below P99.9 admission; merged
top64 samples have no worker/op identity; and scheduler observations have
different accounting boundaries from wall/thread-CPU observations. Full-process
advisory coordination does not prove exclusive ownership of the physical host.
These restrictions are correctly retained in the generated report and the
predeclared interpretation framework.
