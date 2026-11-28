# What can actually be shared?

This is a specification result and an interpretation of the experiment, not a
claim of a new mathematical theory or algorithm. Temporal relations, progress
frontiers, common subexpressions and shared leases have prior art listed in
`prior-art.md`.

## Independent conditions are a product, not automatically one clock

Write a record's observation predicate as

`identity(key) AND committed(transaction) AND born <= snapshot < retired`

`AND observation_time < deadline AND captured_generation == group_generation`.

Several components may share a representation of this predicate. Nevertheless,
new-reference eligibility, already-granted reference safety, and recovery
retention still need evidence. The scalar-prefix counterexample in `model.md`
shows that independent cuts cannot all be exact prefixes of a single order.
It does not prevent tuple encoding or conservative summaries.

## Sharing a lifetime requires an invariant about future updates

Suppose the API declares that all members of a known domain receive the same
lease updates. At state position `sigma`, for each member `i` in group `g`, let
`L_g(sigma,t)` be that lease's validity and let `M_i(generation_g(sigma))` test
its captured incarnation.
Then its lifetime predicate factors as

`valid_i(sigma,t) = L_g(sigma,t) AND M_i(generation_g(sigma))`.

Store `L_g` once and evaluate it during lookup. At sequential API-operation
boundaries (or with equivalent atomic publication on both sides), updating that
shared value gives exactly the same member predicates as materializing the update
into every member. This follows by substitution into the expression, not by a probabilistic
assumption. The shared representation removes repeated metadata assignments;
it may add a dependent read, retained domain state and synchronization.

Equal deadlines **now** are insufficient. If the API later allows just member
`a` to change its deadline while member `b` remains unchanged, a shared scalar
cannot represent both new values. The representation must split the domain,
add a member override, move a member, or retain additional information. The
cost of that split or override cannot be omitted from an arbitrary-TTL claim.

The cohort experiment enforces the shared-update contract, with fixed,
nonoverlapping memberships. The singleton comparator is the opposite boundary:
one member and one group are the same record. Fusing their fields removes the
extra lookup and duplicate metadata without making any independent lifetimes
share a deadline. Neither boundary establishes an adaptive grouping algorithm.

## Conservative certificates share information by accepting extra work

For deadlines in spatial cell `C`, maintain `b_C <= min(deadline(C))`.
If `now < b_C`, nothing in the cell is due. If `b_C <= now`, the certificate
alone cannot distinguish a real expiry from a minimum that was extended or
deleted; actual records must supply the missing information.

The flat/tree/global variants make this tradeoff explicit. A hierarchy reduces
the cost of finding candidate cells. It does not make stale candidates precise
or bound the occupancy of an unbounded cell. Repeatedly renewing one minimum per
cell can force every resident record to be inspected while removing none.

One extra global minimum gives a constant-work shortcut when `now < global_bound`.
Actually having no expired records is insufficient when the bound is stale. A tree
must therefore justify itself by useful sparse discovery after the global
minimum becomes due, relative to its insertion/shortening/repair work.

## Why the sequential global certificate is not a concurrent algorithm

A concrete counterexample rules out an appealing but incomplete repair scheme:

Assume the scan-to-CAS interval does not exclude writers, the writer only lowers
the scalar with atomic_min, and the cleaner validates no version, dirty state or
handshake besides equality of that scalar. The interleaving is possible even
under sequentially consistent memory ordering.

1. The global certificate is stale at `3`; the cleaner observes existing
   records with actual earliest deadline `100`.
2. A writer publishes a new deadline `5` and executes `atomic_min(global, 5)`.
   The global value remains `3`.
3. The cleaner compares global with its remembered `3` and successfully
   changes it to `100`.
4. A cleanup at `5` now skips a due record.

Release/acquire ordering cannot detect the invisible-to-the-scalar update.
Correct upward repair needs some additional change evidence or exclusion
protocol. Version counters, locks, dirty-state handshakes or a different
representation may work, but each has its own proof and physical cost. This
counterexample is executable in `model_checks.py`; it is not a bug in the
sequential `GlobalFlatStore`, which uses exclusive `&mut self` access. It concerns
complete expiry discovery; a `get` that checks the record's own deadline can still
reject the expired value. It does not rule out every CAS or scalar protocol.

## Persistence is a separate witness

A common event record can describe a lease update, incarnation change or
transaction publication. A durable success additionally requires the actual
bytes and recovery information to reach the promised persistence domain before
acknowledgement. An in-memory coordinate does not establish that event. Likewise,
a durable renewal delta must retain enough prior value state to replay it; the
old value cannot be dropped prematurely merely because its previous deadline is
past at recovery time. The independent API follow-up is issue #11.
