# Where the hot-read gain comes from

This is a mechanism explanation for the fixed code, not a new asymptotic lower
bound or a measurement of cache-coherence events. See the versioned prior-art
review and the exact-ELF inspection for source and instruction evidence.

Baseline stores inline native records and protects a shard with parking_lot
RwLock. Each read acquires/releases the same shard reader count. The frozen
x86-64 ELF contains locked read-modify-write instructions on that shared state.
When many short read callbacks target the same shard, this state is shared
write traffic even though the application payload is read-only.

Inline also performs synchronization. A reader writes its own padded participant
slot with SeqCst, checks the shard gate, performs its callback and clears its slot
with Release. With no writer, the gate is unchanged and reader slots are distinct.
The ELF's reader announcement is still an xchg, but it targets a participant's
own location. It deletes competition over one central count by using more state.
Neither Local Seal nor historical views, per-value Nodes, Arc or an ownership
registry is necessary for this particular pure-read benefit.

When a writer enters, it must close the gate, inspect O(P) participant slots,
wait until borrowers have finished, and reopen admission. The reader-writer
interaction has moved into these slots and the gate; it has not vanished. For
S shards and P registered participants the padded slots cost 64(S+1)P bytes,
excluding table/layout overhead. Fixed exclusive registration is a real API
restriction, not a free optimization for an unbounded dynamically threaded API.

The parked-writer control preserves reader source but adds writer mutex work.
Only writer-writer contention can park; admitted writers waiting for readers,
and readers waiting for the gate, still spin/yield. Source equality does not
prove cost equality: layout and the new mutex's physical placement also matter.
Fair transaction release is another distinct control; the actual 0.13.0 lock
does not have the old automatic fairness policy. Neither control is adopted
as a default after the completed complete-path CPU/throughput/tail campaign;
see the final report for its conditional gains and regressions.

## Native ownership is a necessary boundary

An arbitrary callback can retain its valid borrowed `&V` until it returns.
If V is not Clone, a writer cannot simultaneously return that same V as an
unrestricted owned value that the caller may move, mutate or destroy. Under
this synchronous owning-return contract, the associated wait must remain until
the borrow ends. Moving it to an asynchronous ticket is a semantic change.
Changing to an immortal or reference-counted value adds a different cost or
contract. This argument does not require unrelated keys or shards to wait.

Likewise, a callback may have external effects. Optimistically executing it and
then retrying cannot preserve an exactly-once FnOnce contract. A native load
from a freed or concurrently mutated object is not repaired by later version
validation. These constraints are why scalar seqlock figures are not equivalent
native-lifecycle controls.

There is no universal finite writer latency bound when a required borrower may
pause indefinitely. Test callback duration and scheduler behavior therefore
belong in any tail interpretation. The fixed-work experiment measures a finite
batch; fast workers finish and leave, so its P99.9 is not a steady-state service
SLO. No claim of a universal no-cost hot-read path follows from this research.

## The smallest actual deletions

The transaction guard container is not a semantic requirement: N already bounds
the declared footprint. Its safe stack representation removes one allocation
without a participant registry, new synchronization mode or extra heap structure.
It adds O(N) stack guard-handle storage, not O(N*sizeof(V)) retired payloads.
The completed campaign nevertheless does not support adopting the array as a
default: lower allocation count did not become a general throughput/CPU win.

The initial control kept an unaccepted insert candidate in an outer Option to
remove its destructor from the shard critical section. The final separately
validated adoption patch is smaller: it returns the unused owner through the
existing generic result R. The originating call still waits for that destructor
before returning false; other operations no longer inherit this unnecessary
lock hold. This is narrower than claiming every possible Drop or I/O-error
rollback runs outside locks. The final patch has no independent timing claim;
its durable health-check ordering boundary is documented in F_HANDOFF.md.
