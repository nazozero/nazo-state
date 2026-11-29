# Independent C4 report and recovery review

**Verdict:** no remaining factual or semantic reporting blocker was found in
the bound files below. The report supports a scoped native ownership result
and mixed full-path measurements. It does not claim a universal performance
advantage, a new global reclamation category, completed concurrent Q, or a
synchronous persistent implementation. This review is not approval to merge
the production branch.

The reviewer did not author the report or the measurement results. This task
read the final text, actual frozen harness, raw CSV records, and the numeric
audits; it did not run another benchmark or test campaign and did not modify
the report, prototype, harness or experiment contract.

## 1. Exact reviewed documents

| Artifact | SHA-256 |
| --- | --- |
| `REPORT.zh_CN.md` | `99cc308c06dfcf884bc3a050272d7afd591fe316b2a51192acdad2419f22ca0d` |
| `README.md` | `17fc0a879026a654572a6abf29887a18e50fd9fac5bfbca0258ee0fac8033020` |
| `RESUME.md` | `78a3f9a83874845ce89a094c0b8a082b3864c29baee5e2b8d9b2ee31b79fcd7a` |
| `sources/C4_MEASUREMENT_AUDIT.md` | `113741b42a9ebe36605def88e0e9e6429ed07b272f75cd5ad9b7448c483d0efc` |
| `results/c4-audit.json` | `08353c046e8e07c46aee6e5c77392e1597c7a8200617dcb85905b8727a9c16a3` |
| `results/c4-root-audit.json` | `0442807bbaed69740139b46bbf7eee7f828c1aef641d2160db4e0c3322760d95` |

C4 implementation freeze is
`d48efac4d9cd8680fefe8e925ee2285ef158db4e`; both complete datasets are fixed at
`2551d66e1635c1d422e3e094dbc27f86b23fd82d`. The fixed-count and concurrent run
HEADs are separately identified as `788f2c587357c3a50db4fd7ca2322d5f4e1a2538`
and `60ead124fec55976731a45b2a0e3c65244dca29c`. The audits bind the 25 measured
source files to the implementation freeze and the six named executables to
the receipts. This document does not relabel a later source as measured.

These hashes bound this review's acceptance. A subsequent unimplemented
research-frontier note, or an added link to one, is not automatically covered
by the C4 source, model, hardware evidence or this document review.

## 2. Independent arithmetic performed for the report

The reviewer independently read `results/partition/runs.csv` and
`results/partition-concurrent/runs.csv`, without importing either runner or
auditor, and recomputed both main report tables:

* All 12 fixed-count conditions, three builds each: lifecycle median, minimum
  and maximum, **108 printed numeric values**.
* All six concurrent conditions, five backends each: successful writer
  operations divided by the matching process's collector-row lifecycle
  duration, then median/minimum/maximum across the three repeats,
  **90 printed numeric values**.

All **198 values** match the report's three-decimal presentation. The
concurrent calculation used raw operations and raw lifecycle duration rather
than accepting the precomputed completed-rate column as its input.

Additional direct raw-record checks agree with the report:

* The 64-key, 3R/4W completed-rate result is 362.518k/s for Partition,
  286.418k/s for Trace and 261.004k/s for indexed Edge. The three observed
  ranges do not overlap between Partition and either candidate control.
  Reader throughput reverses: 22.065M/s versus 23.724M/s and 26.340M/s.
* At 1,024 keys, both the 3R/1W and 3R/4W candidate comparisons preserve the
  lower completed writer rate despite lower collector wall time. At 16,384
  keys, the 384.395ms to 3.403ms collector change does not imply a comparable
  multiplier in completed writer rate.
* Constant-hash, 16,384-key, held-Root lifecycle is 364.103ms for Trace and
  554.994ms for Partition. Removing the index does not remove the exact
  33,792 historical queries and 35,840 examined-death observations.
* The 16,384-key sparse Entry condition has 18,431 indexed births in Edge,
  zero in Partition, 2,080 examined deaths in both, and 16,385 held live
  native objects in all three builds. Trace's cumulative unique marking
  count is 540,704. These are metadata/work counts, not allocated byte or
  resident-memory measurements.
* The report's C3 post-setup/lifecycle distinctions, old-Root collision
  counterexample, concurrent completion reversals and final-drain figures
  agree with `results/edge/runs.csv` and `results/edge-concurrent/runs.csv`.
* The selected C4 reader/writer P99.9 values, 64-key Partition final drain
  of 25.712ms, small-table bad throughput round, and 576/2,272 minimum writer
  sample counts agree with the corresponding raw role rows.

This is an independent check of the report's tables and selected narrative
numbers. The separate numeric audits perform the broader 18,096 nonempty
summary-cell and 1,560 empty-cell checks, stdout reconstruction, full trace
checksum/accounting checks, and source/binary binding. This reviewer does
not claim to have independently repeated every one of those checks here.

## 3. Timing endpoints and tail scope

The final report distinguishes these different intervals:

| Quantity | Included work and limit |
| --- | --- |
| Fixed-count operation window | Commits, actual current/held reads and inline collection while the initial permission is held; excludes the subsequent completion work. |
| Fixed-count post-setup completion | Subtracts setup from the complete lifecycle; retains held-permission release, final collection, final current-state validation, Domain destruction and final identity-ledger checks. |
| Fixed-count lifecycle | Begins before native/Domain construction and ends after Domain destruction and the final identity-ledger verification. Diagnostic/expected-array allocation alone is outside this clock; its use and validation are inside. |
| Concurrent completed writer rate | Successful writes divided by coordinator pre-barrier-start through joins, final collection, validation and Domain destruction. Initial Domain construction is outside this interval, but inside whole-process wall/CPU. |

The fixed-count setup includes the existing quadratic duplicate-key check
and initial capability preparation. Medians of separate timing components
need not add to the median total. The report does not combine the concurrent
barrier endpoint with the initialization-inclusive fixed-count endpoint to
compute an algorithm speedup.

Tail observations come from independent latency passes. Writers sample every
completed logical write, including its failed conditional attempts and any
inline collection. Point readers sample one operation per 64. Reported tail
numbers are medians of the three emitted per-run quantiles, not a quantile of
all three runs' raw samples. Those individual samples were not preserved, so
numeric agreement cannot independently reconstruct each per-run quantile.
Small sample counts and different actual write pressures remain explicit.

Observed three-run minimum/maximum ranges are not confidence intervals or
production SLO estimates. The concurrent five-backend experiment rotates
three positions per backend, not all five; the fixed-count three-build order
does cover all three positions per condition. Shared-guest variation and the
absence of verified physical isolation/PMU measurements remain limitations.
Collector wall measurements do not supply a complete execution profile or
a causal hardware attribution; the final text labels the remaining cost
locations as subjects for further attribution.

## 4. Native semantics and mathematical limits retained

The revised report correctly scopes the support-cut prefix to identities
already successfully published through the cut root. A fresh object allocated
privately before a cut but first published afterward is outside that prefix.
The theorem is not stated in terms of allocator wall-clock birth time.

Full Root permissions and exact Entry permissions remain different rights.
Owned recovery waits only for other permissions that cover its target and
for its unique responsibility; unrelated rights need not finish. Stable
Hash/Eq-dependent key state is required for map semantics. A snapshot fixes
the View's key/Entry associations and does not freeze arbitrary Value
interior mutability.

The C1–C3 exclusive Domain-drop panic limitation is now separated from C4's
owning RAII batch. C4's tested ordinary-unwind cleanup is not a promise about
process termination, failed allocation or a second destructor panic.
Zero `indexed_births` and pending-only `retained_objects` do not imply zero
current native support: the current N entries remain until final Domain
destruction. The reported representation saving is therefore not inflated
into a native-memory or RSS saving.

The current conditional publication contract checks the entire expected
View. An intervening successful publication invalidates a stale proposal
even if its write set is disjoint. Permitting both proposals under a future
local read-set contract is an API change. Atomic whole snapshots and
read/write dependencies still require proof; two separate roots do not
automatically create an atomic multi-root transaction.

Concurrent Q remains a conditional composition, not implemented or timed
work. A region death requires removal from the complete successor
interpretation closure, including routing and overflow aliases, with no
resurrection. Entry projection cannot revoke other Root/region permissions.
Changing native support inside an already published mutable Local Seal
region lies outside the present immutable-support proof. Finite generation
renewal and synchronous durable winner selection retain their own proof
obligations.

## 5. Recovery and final conclusion

All local file/directory targets linked by the three bound navigation/report
documents exist. README identifies implementation freezes separately from
run/data/audit commits, and RESUME starts with the current completed C4 state
before the preserved chronological hypotheses and obsolete next steps.

The recovery instructions correctly preserve completed campaigns instead of
rerunning them. They distinguish the current `run_edge.py`/`run_followup.py`
overwrite guards from historical scripts that lack them. They also disclose
that the generic old C1 `bench` and C2 `lifecycle` executable paths were later
rebuilt; preserved source/data/assembly receipts are not falsely described
as currently available old binary bytes. Named C2/C3/C4 artifacts and their
receipt identities are separately described.

The accepted headline is the removal of this construction's separate
birth-owner inventory and Owner HashMap while retaining its native contract,
followed by a local measured benefit and explicit counter-regimes. The
report preserves the 1,024-key reversal, collision/Root penalty, reader and
tail regressions, remaining root contention and flat metadata cost. It
neither claims global priority nor derives a universal lower bound from a
slow implementation. No further report correction was required at the
document hashes in section 1.
