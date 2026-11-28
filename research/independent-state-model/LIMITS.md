# Contract constraints and counterexamples

These are elementary, explicitly scoped deductions. They are not asserted to be
new theorems, nor do they establish that the baseline representation is optimal.

## 1. Time knowledge must be sufficient for the decision

A record with exclusive deadline d is live at protected observation time t iff
t < d. A stale time sample c < d, with no upper bound on intervening suspension,
is compatible with both t < d and t >= d. If all other observed state is equal,
the same algorithmic answer must be wrong in one execution.

More generally, with certified L <= t <= U, U < d proves liveness, L >= d proves
expiration, and L < d <= U requires more information. A stale monotonic sample
usually supplies only L. This does NOT require a syscall or even a clock read on
every operation: permanent/absent entries, a proven expired unchanged record,
hardware clock information, or another valid certificate can avoid one.

Counterexample to pre-lock sampling: a reader samples before d, waits for a
writer until after d, then returns the record. The baseline explicitly forbids
that result. An already admitted borrowed callback may continue past d; a TTL
is not revocation of a reference midway through the callback.

## 2. Borrowing and owned removal impose a dependency

Let an arbitrary native V own an allocation. A read callback borrows V, pauses,
and may later inspect the allocation. If remove returns that same uniquely owned
V meanwhile, the recipient may immediately destroy or mutate it. The retained
borrow is then invalid. Therefore owned removal cannot safely complete while
such a borrow may still be used. This argument holds even with visible readers
and unlimited internal memory.

Consequently arbitrary indefinitely paused callbacks and a remover guaranteed
to complete independently of them are incompatible with this ownership API.
Unrelated operations may still progress. A guard/shared owner/deferred token,
copying where allowed, waiting, or restricted callbacks changes the design space.

For a separate reclamation result, assume no reader announcement, stack/runtime
inspection, hardware tracking, revocation or callback restart. A writer cannot
distinguish no reader from a paused reader of each retired version in turn. To
remain safe in all such histories it must retain all potentially borrowed
versions. This is NOT a universal claim that every read requires a shared write.

## 3. Arbitrary exactly-once callbacks cannot be blindly retried

Start x=0. Two callbacks each return `(Put(x+1), x)`. If both execute on x=0 and
both successfully return their produced results, both return 0 and propose 1.
No legal serial history of these operations has that outcome: it must return
0 and 1 and leave 2. Reordering publication alone cannot repair the observations.

Under opaque FnOnce and opaque result R, there is no general way to rerun,
undo, or rebase a callback. A protocol must prevent incompatible callback
executions, offer an allowed abort/retry outcome, or know a restricted operation
algebra that permits another implementation. Validating/locating optimistically
BEFORE protecting and invoking a callback remains possible. This does not rule
out all OCC, descriptors, combining or optimistic read paths.

A separate rule is memory legality: validation after a racing non-atomic read
of arbitrary V does not erase the data race. Safe snapshots and commit validity
are distinct proof obligations.

## 4. Arbitrary deadline information cannot disappear

Fix n distinct keys and values and let each deadline independently take U
distinguishable finite times. There are U^n observable states: a query between
two different deadlines distinguishes the corresponding states. An exact
representation therefore needs at least log2(U^n) = n log2(U) bits of
distinguishable information in this model. Compression can exploit correlations;
it does not encode all independent assignments in a single global deadline.

## 5. Record-only extensions leave a provable worst-case scan

In the restricted model where an extension updates only the actual record and
leaves EVERY summary unchanged, initialize n deadlines to a, extend them to z>a,
and clean at a <= t < z. Until it reads slot j, cleanup cannot distinguish all
slots extended from all except j extended. The second state contains an expired
record. Certifying zero expirations therefore needs Omega(n) record probes in
the worst case. Extra update metadata or a different interface changes the
premise. This is not a universal lower bound for all O(1)-update structures.

The research target must therefore account for the information paid on update,
the maintenance debt retained, and the cost of certifying a negative result.
