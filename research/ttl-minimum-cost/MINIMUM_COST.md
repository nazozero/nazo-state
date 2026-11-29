# Minimum necessary TTL work

Final adoption is the C3 API-only unit. Earlier timing ratios are descriptive shared-guest observations; see [COORDINATION.md](COORDINATION.md). Source and work-count deductions are separate from timing attribution.

## Contract before representation

An entry is visible at its protected observation time exactly when it has no deadline or `now < deadline`. A deadline is exclusive. A borrowed V remains protected by the existing shard guard even if time passes during the callback. Expiration is not permission to reclaim a borrowed value. A transaction observes one time after all declared shards are locked; writes become visible atomically. Synced durability remains prior to publication.

Physical reclamation is separate: `sweep(budget)` visits at most that many shard positions and scans due shards; it is not a fixed nanosecond or record budget, and not an atomic global snapshot. Embedding hosts choose when to call it. The project has no background runtime or dedicated timer thread.

## Work that can be absent

| Path | Necessary time information | Final decision after C1/C2 |
|---|---|---|
| Absent key or permanent-record read/update/remove | None | Already conditional in F7; retain |
| Transaction containing only absent/permanent residents | None | Both conditional-sampling candidates measured; keep F7's existing unconditional sample in the final narrow patch because the combinations do not pass full-path nonregression |
| Transaction containing finite deadlines | One common protected observation | Keep the original F7 transaction body byte for byte; no per-key time sampling |
| Durable untimed Put/Delete | No conversion of monotonic time to wall time | Logical removable work identified, but restore the original encoding body; no independently established durable-path speedup |
| Durable transaction containing finite Put deadlines | One wall/monotonic pair for those encodings | Keep the F7 shared pair and conversion assumptions |
| Zero-budget sweep | No state observation | Experimental early return wins locally; omit it from the API-only adoption to keep one independently useful change |
| Complete sweep | No change to cursor modulo power-of-two shard count | Experimental cursor load is not promoted; retain the F7 sweep body |
| Visited summaries all infinite | No time comparison is logically needed | Lazy sampling adds checks to finite-summary paths; retain F7 after the adverse complete-path evidence |
| Native deadline-only mutation | Key resolution, write guard, live check if previously timed, lower-bound maintenance for finite new deadline | No reconstruction, copying or destruction of K/V |

A source clock call is not necessarily a kernel system call: the Linux implementation may use vDSO. No syscall or cache-counter saving is inferred from the call count alone.

## Queries and exact clock accounting

Checking whether a value is live and returning a remaining TTL are different queries. F7's `read`/`PreparedRead` need no clock for an absent or permanent record and one fresh monotonic observation for a finite resident. They do not expose the deadline. The existing public route to the deadline is `update` with `Change::Keep`, which still takes the shard write lock and passes `EntryRef`. A caller converting that exact deadline to a remaining duration must obtain its own observation; the shared entry-validation observation is not exposed. The final competitor campaign measures this real public route, including both time observations, against Kevy's public `ttl_ms`; it does not invent a cheaper native query API for the control. Both report milliseconds for the comparison, with live finite state checked away from a boundary.

The new absolute-deadline setter does not itself compute a relative duration. On a missing key or permanent old record it performs zero current-clock reads; an old finite record requires one `live()` observation. A finite new deadline still requires the existing conservative-bound calculation and possible lowering. A relative-TTL caller additionally pays `Instant::now() + duration`, inside the measured operation in the final external campaign. Cancellation of a finite record requires its live check and changes the exact deadline to `None`; it leaves any earlier conservative summary for a future safe repair. The durable setter additionally uses the existing wall/monotonic conversion pair and full synced record. These are source-path counts, not measured syscall counts.

## Costs that were not eliminated

An arbitrary finite deadline may fall immediately on either side of the current time. Without a sufficiently fresh time observation or already-valid comparison certificate, the two states cannot be distinguished exactly. A cached shared clock changes the contract unless its error is accounted for; a publication thread and shared counters also have actual synchronization costs. No such structure is added here.

A shard-level conservative minimum only says whether a scan might be needed. If it is due, it does not identify the due record. Without a further position index, an adversary can place the only due record in the last inspected resident; worst-case work is linear in the shard representation. Extending or cancelling the record that supplied the old minimum can also force a full scan with zero removals. The earlier #5 counterexample remains valid. The new API avoids copying V, but does not claim to remove this scan debt.

A heap or wheel can identify timers more directly, but must represent and maintain identities, updates, cancellation and capacity. A complete expiry path also pays a primary-map lookup (unless a stable native coordinate is legitimately maintained), removal and eventual destruction. Ordinary records should not pay for an index that a workload does not need; the component controls keep Direct's no-handle record layout and charge the indexed alternatives for theirs.

For k actual expirations, removing k distinct native owners and running their destructors is unavoidable under the current ownership contract. A timer structure can change discovery and scheduling; it cannot make an arbitrary destructor constant-time. Destruction occurs outside shard locks in the inherited Store. Concentrated expiry therefore remains a latency consideration for the host even with fast discovery.

## Why not use a shared scalar minimum

The inherited #12 counterexample is decisive: stale global value 3, concurrent writer publishes 5 without changing that minimum, cleaner raises 3 to 100. Value-only CAS cannot see the intermediate unchanged publication. Release/acquire does not add the missing evidence. The existing per-shard bound uses the same write-lock exclusion as deadline mutation and repair; retain it. No global counter, repair protocol or tree is introduced.

## Native and durable renewal

`set_expiration(key, deadline)` succeeds only for the current live incarnation, as observed under its write lock. None cancels expiration. Setting an elapsed deadline on a live value returns true but makes later observations absent. An already-expired resident returns false and is not revived. No generation handle or key cloning is required.

The durable setter borrows the resident K/V for serialization and emits the existing complete Put, or Delete when the proposed deadline is already elapsed at encoding. It waits for sync before publishing the in-memory deadline. This is deliberately not a TTL-only WAL delta: replay may discard the original expired Put before reaching a later successful renewal, so a bare renewal delta would otherwise lose V. Full Put retains recovery correctness and the existing schema, but still serializes and writes V. No WAL-byte, fsync, or physical-power-loss improvement is claimed.

If an old deadline passes while sync is pending, a renewal accepted at the locked live observation may still publish. The original update API has this same observation-before-publication behavior. If the new deadline itself passes while sync is pending, it remains that exact elapsed deadline; it is never extended relative to the response.

## Adoption rule

The final API-only source change introduces no Store/Shard/Record fields and no shared state on ordinary data operations. Deleting its three inserted blocks restores both production files byte for byte to F7: 40 lines of native API/helper, 31 lines of durable API, and 17 lines of a failed-publication unit test. All pre-existing method bodies are unchanged. That is a structural result, not a promise that every compiled workload becomes faster. The final extracted implementation has its own source-bound competitor campaign and correctness gates. C1/C2 results are not reassigned to that implementation. Component heap/wheel ratios do not certify a full-engine replacement.

## C1 observations and C2 bounded follow-up

C1 retained evidence shows finite no-due sweep 387.323 vs F7 226.488 ns/pass and mixed-TTL tx2 193.312 vs158.262 ns/op (three-run medians in the shared guest). Assembly confirms extra per-shard lazy-state checks, a stack cursor reload and differing loop layout; this does not identify a PMU cause for every cycle. C2 removes that loop state, retains only zero-budget/full-cursor simplifications, and tests a single short-circuit finite-resident predicate before transaction time sampling. The latter has an extra temporary reference array and a predicate traversal, so N=8/32 controls are required. C1 ordinary and lifecycle regressions remain recorded and prohibit default promotion of the C1 combination.

C2 completed its separate 348-row campaign. Mixed-TTL two-key transactions remain 20.6% above contemporaneous F7 median, TTL32 read transactions 8.3% above, and four-worker mixed-byte CPU cost 33.7% above. These are observed shared-guest ratios, not a PMU causal attribution. They are enough to withhold general promotion. Both experiments remain reproducible at their fixed commits; the final handoff retains only native/durable deadline mutation and its required tests. No new expiration algorithm, default timer index, background thread or policy layer is introduced.
