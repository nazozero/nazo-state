# Raised-gate experiment

The authoritative deadline is each resident record's exact `Option<Instant>`. The gate controls admission to physical maintenance. In af3f425 a finite publication can lower the gate. Moving the last deadline later or removing it leaves the old lower bound in place. Any due line admits a sweep of the entire shard. The first scan repairs the lower bound, which explains why the next scan can examine zero records. The 256 shard probes are still performed. The sweep's examined counter measures occupied entries. The table walk also traverses its control bytes, and its runtime depends on capacity.

## Sufficient information

Let g be the gate tick. Each shard keeps an upper bound c on the number of resident records at g, and a lower bound r for every finite resident tick greater than g while c is finite. The value usize::MAX represents unknown multiplicity and is sticky under withdrawals. NO_EXPIRY exceeds every finite tick. The writer already holds exclusive access to the shard. Readers and borrowed handles still use the exact entry deadline.

| Transition | Operation under the writer lock |
| --- | --- |
| Add t below g | Old g bounds everything else. Assign r = g, c = 1, g = t. |
| Add t equal to g | Saturating increment of c. |
| Add t above g | Lower r to the minimum of r and t. |
| Remove t at known g | Decrement c. At zero promote g to r. A finite successor starts with unknown multiplicity. |
| Remove another tick or unknown g | Retain the existing evidence. |
| Reclaim a due shard | Compare each record's exact Instant to the single sweep observation, remove only elapsed records, and rebuild the evidence from the survivors. Destruct retired records after releasing the writer lock. |

Ordinary Put counts a new finite publication without subtracting its old deadline. Delete, take, and Put without a deadline can leave surplus debt. Exact deadline setters withdraw what they replace after the persistence callback succeeds. The gate only moves later when there cannot be another resident at or below its old tick. A missed withdrawal or a stale r can only cause an early admission. A newly smaller tick establishes its own count even if the previous multiplicity was unknown. Adding to an unknown count keeps the sentinel. A lower-bound comparison with a concurrently observed gate retains the baseline's pre-lock and under-lock check. No gate can hide an elapsed resident after the relevant write has completed. The sweep remains a bounded sequence of shard visits, with the existing concurrency and sampling semantics.

Monotone tick conversion groups pre-origin and out-of-range times conservatively. All residents in an equal encoded tick must be covered by c, including those with different exact Instants. Physical deletion still uses the exact time. The infinity sentinel is outside the finite encoding. Recovered values go through the same existing insertion and mutation paths, reconstructing volatile evidence from the restored deadlines. Checkpoint bytes, WAL representation, sync sequencing and receipt semantics are unchanged. Logical visibility and key/value identity do not depend on c or r.

## What the bound cannot decide

For the same observed key A at tick 1 and the same gate 1, another resident B can be at 1, 2, or 100. Extending A to 100 cannot distinguish those states using only its old and new deadline and the gate. Leaving B at 1 requires a sweep at 1. Leaving B at 2 prohibits promoting directly to 100. The baseline must obtain additional evidence before it can exclude either case. In an unindexed shard, one unexamined arbitrary resident can still witness the old minimum. This is a worst-case lower bound conditional on the retained information; the exact-record table already contains the answer.

With at most n equal earliest deadlines, exact detection of the last withdrawal for all histories without other table probes requires n+1 distinguishable states. Consider nested initial sets {1,...,i} and {1,...,j} for i < j. Withdrawing the first i keys supplies identical per-key transitions. One set is empty and the other still contains a witness. A summary exact in this model therefore needs at least log2(n+1) bits or equivalent existing information. The conservative algorithm can admit an early sweep and does not require an exact answer for every history.

The bounded candidate distinguishes the last counted old deadline of the U workload and knows a conservative next tick. With three distinct deadlines a withdrawal can promote to an unknown successor and the next cancellation can still cause an empty sweep. Same-deadline Put overwrites or delete/reinsert churn can also preserve stale debt. Genuine sparse expiry still costs the capacity of all due shards. Reclaiming m distinct native owners requires retiring those m owners; releasing table spare capacity additionally requires explicit shrink. The candidate adds no per-key location or version and accumulates no history with repeated renewal. Its finite-deadline write and sweep work, shared cache footprint and complete API costs require measurement.

The module `deadline_debt_tests` includes a bounded two-key oracle enumerating eight steps with cancellation, renewal, conservative Put/Delete, and sweep rebuild at four cutoffs, plus focused tests for duplicate deadlines, an unknown successor, stale churn and saturating counts. The oracle covers the finite model only. Concurrency, restoration, encoder failure and public native ownership contracts use the existing production integration tests.
