# Experiment contract

This is a new fixed-count workload, not a replay of round six. Each worker
completes the same specified number of operations and its fixed 100-step mix.
The comparison includes the last worker's completion: starvation cannot make
an implementation look faster by silently changing the read/write ratio.

Native values contain a non-Clone Vec and String. Data is physically initialized,
observed during operations and validated byte-for-byte at the final state.
Paired operations use one declared-key transaction, including paired reads.
Callbacks are FnOnce and synchronous owned returns are preserved. Native Drop,
complete final validation, initialization and operation phases are distinguished.

Throughput and latency use separate processes. Throughput has no per-operation
clocks, histogram/census counter or global Drop counter. Latency processes retain
exact integer-nanosecond histogram counts so all printed quantiles can be audited.
Report the sample count, min/max across repeats and every negative result.
The per-thread completion span measures imbalance in this finite workload; it
does not prove bounded scheduler wait or lock fairness under arbitrary pauses.

CPU is measured for the common operation phase and whole lifecycle separately.
OS RSS/PSS snapshots are observed, with thread/allocator retention included;
allocation census is a separate executable and is not called RSS. Startup,
thread warmup/initialization and post-measurement histogram construction must
not be confused with operation CPU. Fixed participant slot registration and
final destruction remain part of the full lifecycle costs.

The finite matrix and binary are frozen before the first formal run. Predetermined
rotated backend order with reversed pass order and three repeats; no outcome-driven tuning, deletion or replacement
of runs. Each process has a timeout and the campaign has a finite global budget.
Failed or censored processes remain failures; they are not replaced with a faster
rerun. Exploratory results on this shared guest do not establish physical
exclusivity, PMU coherence traffic, isolated NUMA behavior or production SLOs.

Independent semantic tests cover full native lifetime, panic rollback of staged
changes, exact Drop, same-shard keys, zero/large declared footprints, explicit
reader pauses and cross-partition atomicity. Mature locking semantics are taken
from the actual resolved parking_lot 0.13.0 source. Durable patch tests use the
actual root implementation with the candidate diff applied; no fsync is removed.

The exact matrix is `PLAN.json`: 14 conditions, 65 backend/condition pairs,
390 processes and 258,000,000 timed operations. The 900-second campaign budget
caps new process timeouts by the remaining budget; each individual process is
limited to 30 seconds. Three rotations are not all permutations of 4–6 backends.
