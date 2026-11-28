# Independent mathematical review: factorization and upward repair

Date: 2026-11-29. Reviewed read-only during the second measurement round.

Scope: `research/spacetime/factorization.md` and the new
`atomic_min_plus_value_cas_is_sufficient_for_upward_repair` witness in
`research/spacetime/model_checks.py`. No compiler, tests, model script, or
performance workload was run. No other research branch or issue was read.

## Verdict

Both central arguments are sound within the intended restricted scope:

1. A writer that only lowers a deadline-valued certificate can make a relevant
   record change without changing that certificate's numeric value. A cleaner
   cannot validate its older scan merely by comparing that numeric value.
2. Factoring a shared lease out of many member predicates is exact when the
   represented members really share that lease's updates. Equality of their
   current deadlines does not establish that future-update invariant.

The files do not establish a new concurrency algorithm or a universal
impossibility theorem. The current text mostly respects this boundary. Two
small explicit qualifications would make the result substantially harder to
misread: name the repair algorithm's assumptions, and state that the cohort
equivalence is at sequential operation boundaries or under equal atomicity.

## 1. The value-only CAS witness is sufficient

The invariant is `bound <= minimum(current resident deadlines)`, with the
absent deadline treated as positive infinity. Consider this entirely
sequentially consistent interleaving:

| Step | Cleaner | Writer | Actual earliest deadline | Bound |
|---|---|---|---:|---:|
| Setup | | A previous extension left an old bound behind | 100 | 3 |
| 1 | Remembers bound 3 and computes candidate minimum 100 | | 100 | 3 |
| 2 | | Publishes a deadline 5 and performs `fetch_min(5)` | 5 | 3 |
| 3 | | Completes its operation | 5 | 3 |
| 4 | `CAS(expected=3, desired=100)` succeeds | | 5 | 100 |
| 5 | Cleanup at time 5 skips because `5 < 100` | | 5 | 100 |

At step 4 the certificate invariant is false. At step 5 the discovery mechanism
misses a due resident even though the writer completed earlier. The input bound
3 is reachable: renew a former deadline 3 to 100 while retaining a conservative
lower bound.

The same failure is possible if a writer lowers the certificate **before**
publishing the record, provided both actions occur after the cleaner's scan
and before its CAS. The result therefore does not depend on the example's
publication-before-`atomic_min` ordering; that ordering should not be treated
as the sole cause.

An atomic RMW that writes the same value is still an event in the atomic
modification order, but compare-exchange comparing only the value cannot
distinguish it from the earlier observation. Even sequential consistency
permits this schedule. Acquire/release synchronization may make the writer's
record update available to a later read, but it does not automatically
recompute the cleaner's already-derived candidate of 100. Strengthening memory
order alone does not fix this algorithm.

### Assumptions to state explicitly

The witness applies when:

- The certificate contains only the conservative deadline value; no version,
  dirty bit, ownership token, or other change witness participates in validation.
- Record updates can overlap the interval between the cleaner's scan and its
  upward publication. The cleaner does not exclude updates for that interval.
- Writers publish their deadline and lower the certificate, without an
  additional post-repair handshake that restores the bound in this schedule.
- The cleaner accepts its precomputed candidate solely because its value CAS
  finds the remembered numeric bound. It does not subsequently validate the
  scanned state before allowing the raised bound to be trusted.

Record access itself can be safely synchronized or snapshot-based; no undefined
data race is needed. This is a stale-summary validation failure, not an argument
that scanning a plain concurrent `HashMap` is legal.

### What the witness does not prove

- It does not reject every algorithm using CAS, a scalar word, or a global
  certificate. A tagged word, exclusion state, retry/handshake, or different
  representation changes the algorithm.
- It does not show that sequential `GlobalFlatStore` is incorrect.
- It does not show that exact point reads return expired values: those reads
  independently check the record deadline. The failure established here is
  the certificate invariant and expiration-discovery guarantee.
- It is not a Rust/C++ weak-memory execution test. The Python block simulates
  one permitted serial ordering of the algorithm's atomic/scan events. One
  such ordering suffices to refute the sufficiency claim, but does not prove
  any replacement protocol.

Suggested wording before the numbered example:

> Consider a cleaner that computes a minimum without excluding writers, then
> raises the certificate using only a CAS against its previously observed
> deadline value. Writers only publish their records and lower the certificate;
> no additional version validation or repair handshake is present.

The JSON claim is acceptable in context. Its interpretation should remain
“this value-only validation scheme is insufficient,” not “atomic min and CAS
cannot appear in any correct repair.”

## 2. Shared lease factorization is exact under the declared contract

A fully explicit state-indexed equation is:

\[
V_i(\sigma,t)=L_g(\sigma,t)\land M_i(G_g(\sigma)).
\]

Here `sigma` identifies a sequential or transaction-visible state, `t` is the
clock instant used for TTL, `L_g` evaluates the exact shared lease, and `M_i`
checks the member's captured incarnation. Including `sigma` avoids assuming
that one physical clock tick uniquely identifies a state: several renewals or
invalidations can occur at the same clock value. The current notation works if
`t` is understood as an observation including both state and clock; stating
this once would improve rigor.

If the contract gives each current member the same absolute deadline update,
materialized copies and one group deadline have identical predicates at each
completed sequential operation. Changing the group generation can keep old
captured members invalid while later lease renewals succeed. The fixed-member
experiment correctly separates these conditions.

### Equivalence boundary: intermediate states

Substitution proves representation equivalence, not atomic publication of a
multi-member update. In a concurrent system, a loop updating member fields can
expose a partial update unless the implementation provides the required
isolation. A single shared lease update has a different publication shape. A
concurrent comparison needs the same required atomicity and visibility on both
sides.

Recommended qualification for the sentence about identical member predicates:

> At the sequential API's operation boundaries, or when both representations
> provide the same atomic publication semantics, the member predicates are
> identical.

This matches the current sequential volatile scope; it does not require adding
locks or transactions to these experiments.

### Current equality versus future sharing

Two members with deadline 10 can share one deadline today. If the next update
changes only one to 20, their validity differs during `[10,20)`. One common
deadline test applied identically to both cannot represent that state. A split,
override, membership change, or another discriminating field is required. The
current text makes this point correctly.

A future shared-update contract is necessary for **continued sharing without
those extra mechanisms**. Opportunistic interning of currently equal deadlines
remains possible if later independent updates split the representation. The
text already describes this escape and correctly requires counting its cost.
No stronger conclusion that dynamic grouping cannot work follows.

“Same update” here means the same represented absolute lease value, not merely
the same relative increment applied to different deadlines. A common delta
plus per-member offsets is a different factorization retaining additional
information, outside the present shared-lease comparator.

The singleton boundary is useful: when every group has one fixed member, the
member and group fields can occupy one physical record. Removing duplicated
fields and reverse lists then measures layout choices; it does not demonstrate
sharing among independent lifetimes.

## 3. Minor precision improvements

### The no-due shortcut depends on the certificate

“One extra global minimum already gives a constant-work no-due shortcut” is
correct when the certificate is later than `now`. It is not a constant-time
guarantee for every state with zero actual expirations: stale early minima can
still cause all cells to be visited. The previous paragraph already supplies
that counterexample. Adding “when `now < global` holds” removes ambiguity.

### Infinity remains a separate value

An empty cell and no-TTL members use positive infinity; finite `u64::MAX` is due
at `now == u64::MAX`. `model_checks.py` already handles this correctly. A short
reference to that convention is enough; no algorithm change is needed.

## Recommended disposition

Accept the arguments, add the scope qualifications above, and retain the
counterexample. Its failure exists under sequential consistency after the
writer completes. It deliberately remains weaker than a general impossibility
theorem. Shared leases provide an exact factorization under a declared API
invariant, while equal concurrency semantics and later independent-update
splitting remain separate obligations.

## Response incorporated before the final source checkpoint

`factorization.md` now explicitly limits materialization equivalence to sequential
operation boundaries or equal atomic publication, uses a separate state position
`sigma`, states the no-exclusion/no-change-witness assumptions of value-only CAS,
and distinguishes expiry discovery from get() TTL correctness. The global
shortcut condition is `now < global_bound`, including its stale-bound caveat.
