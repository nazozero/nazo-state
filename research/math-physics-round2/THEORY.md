# Discrete results, proof obligations and costs

These deductions do not depend on any contested PDE theorem being true. The
mathematical physics papers supplied proof strategies to examine: exact local
dependencies, conservative residuals, complete exception inventories and explicit
work budgets. The resulting algorithms have direct computer-science precedents;
no theorem below is represented as an independently established novelty claim.

## 1. Observation model

The component state is a fixed finite vector of optional owned records
`(value, deadline)`. `deadline=None` means infinity; all finite deadlines are
less than `u64::MAX`. A read at `t` observes a record iff `deadline>t`. Reads hold
the cell read lock for the borrowed callback. Writers retain the cell write
lock until both record and auxiliary state are ready. Values are not cloned.
Replacement and removal transfer old live value ownership after releasing locks.

An update callback is `FnOnce`, invoked before mutation. The supported panic
case is a callback or deadline validation panic before any staged lowering.
There is no arbitrary-PC crash-recovery promise. Callback interior mutability
and external effects cannot be rolled back, and callbacks must not reenter this
store: a user can otherwise introduce self-deadlock or a cross-cell lock cycle.

The integer cutoff is provided by the caller. This does not implement baseline
`Instant::now()` sampling after lock acquisition. There is no arbitrary-key
directory, growth, multi-cell atomic transaction, WAL, durability or historical
snapshot in these controls. Those are explicit unfulfilled integration gates.

## 2. Why analytic error bounds cannot replace exact residual state

Let compression `q:S->C` and exact query `r:S->V` be given. If
`q(s)=q(t)` but `r(s)!=r(t)`, no function `f:C->V` satisfies `f(q(x))=r(x)` for
all x. Apply f to the equal compressed states to obtain a contradiction.

Thus conserving a sum, an energy or a coarse field cannot preserve arbitrary
exact reads. Zero-error randomness cannot distinguish identical query inputs
either. A small analytic norm error is not a valid replacement for exact expiry
or CAS predicates. Exact residual storage, a restricted query domain or a
conservative *maintenance* certificate is necessary.

Likewise, valid single-key histories can form a cyclic multi-key transaction
dependency graph. No local energy invariant excludes that cycle without an
additional relationship between the invariant and the allowed execution order.
This rejects C0/C1, not every possible multiscale representation.

## 3. Staged minimum tree (C2): a precise control

For each node v, maintain atomic `B_v`. Correctness means that B_v is at most
every authoritative record deadline below v. It does not mean that B_v is an
exact current minimum, or even that it equals the current child-bound minimum.

The complete independent induction is in
[models/REPAIR_REVIEW.md](models/REPAIR_REVIEW.md). Its essential witness is a
ghost certificate `E_v(l)` for each descendant leaf l. Maintain

`B_v <= E_v(l) <= D_l` and `E_child(l) <= E_parent(l)`.

A lowering writer holds the leaf lock while moving its new certificate through
every ancestor gate. It publishes the new record only after that path completes.
An internal repair holds its own gate while reading child bounds. While it holds
the gate, E_v(l) cannot decrease, so even temporally separated child reads remain
lower bounds on the current parent certificate. A leaf repair can raise the
whole ghost path while holding the leaf lock, preserving all old actual bounds.

The no-propagation fast path relies on consistent initialization and on the
previous leaf writer having completed the path before unlocking. A proof about
currently visible records alone omits this necessary historical property.

### Forbidden optimizations

- Skipping a gate when its numerical min does not change loses synchronization
  with a repair that has already read older, larger children.
- Stopping at another writer's low but not fully propagated intermediate value
  can publish a record while the root still has a late bound.
- Recomputing a leaf after releasing its lock can overwrite a newly lower bound.
- Weakening atomic order needs an independent memory-model proof. The abstract
  stale-root litmus is a negative observation model, not a C++/Rust proof.

The retained SC model has 11 bounded positive cases and 6 negative controls. It
explicitly separates both child loads and node publication. Its finite counts
are corroborating evidence, not a parameterized formal-kernel certificate.

### Binary and flat forms

The Rust control also has a star-shaped flat form: one root with all leaves as
children. The same proof applies to any finite child set; replace the two-child
min by the finite meet. A root repair costs O(n) summary reads rather than O(1).
This is an important strong control: both flat and binary forms have an O(1)
quiet sweep, so that shortcut cannot be attributed to a novel hierarchy.

For binary height h, a boundary-crossing mutation performs h internal gate
acquisitions, including gates with unchanged values. An extension does zero.
For flat, a crossing mutation performs one root gate acquisition. Both can
serialize independent shortenings at that root and hold the leaf lock while
waiting. No worst-case lock waiting or wall-clock latency bound is proved.

A sweep visits each structural node at most once. A stale but conservatively
low leaf counts as work even if nothing expires. Worst-case work and space are
O(n). The retired-value buffer additionally uses O(r) transient records for r
actual removals, excluding arbitrary allocations owned by the values themselves.

Mindicator, f-arrays and lock-free augmented trees are direct prior art. The
contribution here is an auditable adaptation to this record-publication contract
and the associated counterexample/cost evidence, not a new minimum structure.

## 4. Exact dirty inventory with one maintenance owner (C3)

For slot i, denote its authoritative deadline D_i, local lower bound L_i,
heap key H_i and dirty bit Q_i. One maintenance mutex protects the heap and its
inverse-position map. Only the maintenance owner changes the heap. Every leaf
mutation/repair is protected by that leaf lock.

### Three-way coverage invariant

At a slot's publication boundary (its leaf lock released), with no pending
cleaner snapshot for that slot, either `Q_i=1` or `H_i<=L_i<=D_i` holds, and
`L_i<=D_i` holds independently. A writer's still-locked intermediate assignments
are not claimed to satisfy this boundary assertion; record observers must take
that same leaf lock before treating its new state as published.
During maintenance there is a third valid witness: the cleaner has captured a
snapshot C_i under the leaf lock and will install it before making another heap
decision or releasing the maintenance mutex. In that interval either `Q_i=1`
or `C_i<=L_i<=D_i`. Merely asserting `Q_i=0 => H_i<=L_i` throughout the procedure
is false; the clear-to-heap-update window is real.

1. **Initialization.** Empty slots have infinity in L and H and zero Q.
2. **Mutation preserving L.** If new deadline d>=L_i, retain L. Existing heap or
   pending snapshot coverage remains valid. Deletion changes D to infinity.
3. **Mutation lowering L.** Under the leaf lock set L_i=d and ensure Q_i=1 before
   the record becomes visible through unlock. If Q_i was already 1, no bitmap
   RMW is required: the only actor allowed to clear this bit needs this same lock.
4. **Leaf repair.** Under that lock inspect the current record. Remove it iff
   actually expired at cutoff; otherwise retain it. Set L to the new exact D,
   capture C=L and clear this slot's bit with atomic fetch_and. Unlocking creates
   the pending snapshot case. Another writer can either preserve C's lower-bound
   relation or set Q again. Updating H=C closes the pending case.
5. **Same-word writers.** Setting/clearing individual bits uses atomic RMW. A
   whole-word store is not valid because different leaves have different locks.

Actual code writes the protected record before some metadata operations within
the same leaf critical section. Publication for this proof is its unlock; other
record operations cannot observe the intermediate assignment. The maintenance
owner must never decide from a pending heap key before installing its snapshot.

### Completeness and the allowed concurrency boundary

Take a record present before `sweep_at(t)` begins, unchanged by overlapping
mutations, with finite D_i<=t. If Q_i was set at entry, it cannot be cleared by a
writer or another cleaner; the relevant bitmap-word snapshot includes it, or
this same cleaner has already repaired it. If Q_i was clear, H_i<=D_i<=t and
the heap eventually reaches it. A leaf repair checks the authoritative record
under lock. Hence every such record is removed, and no live record is removed.

A shortening after a word snapshot can remain dirty until the next call. That
does not contradict this specification. Neither the bitmap snapshot nor the
heap provides a global multi-record linearization point. A `next_wake()` that
returns only the heap root would be incorrect while dirty notifications exist;
this API deliberately does not provide it.

### Finite work even under continuous producers

Each bitmap word is loaded once and each set bit in that snapshot is repaired
once. Every repair sets its heap key strictly after the cutoff or to infinity:
an actually due record was removed. Writers cannot lower installed heap keys.
Therefore a repaired slot cannot become a due heap root again in this call.
Each subsequent root repair removes one element from the finite set of due heap
keys. With D distinct dirty slots and R due-root repairs, **D+R<=n**.

This proves termination in finitely many *local* instructions if each lock is
eventually acquired. It answers the frozen concern about an infinite due-drain
loop: that proposed counterexample does not apply to the private-heap protocol.
It does not prove wait-freedom, lock fairness or a bounded elapsed duration.

Let W=64. There are `ceil(n/W)` bitmap reads and at most D+R leaf inspections.
Individual indexed-heap repairs cost O(log n), giving

`O(ceil(n/W) + (D+R) log n)` local index/record work.

Metadata is O(n), independent of the number of renewals. Repeated shortenings
of an already dirty leaf coalesce notifications but are not free: they still
acquire its leaf lock and write its actual deadline/local bound. Dense repair
must be compared with an O(n) heap rebuild, not only repeated log n sifts.

Go timers, futures-timer, Tokio's lazy extension and GC remembered sets supply
specific precedents. Their detailed differences are in [PRIOR_ART.md](PRIOR_ART.md).

### Strengthened dense control: adaptive full refresh

The first diagnostic batch exposed substantial concentrated stale/dense work.
Both the eager and deferred heap now have an additional adaptive constructor;
the original controls remain available. This is a known scan-and-heapify
technique, not a new mathematical algorithm.

For n>0 set L=floor(log2(n))+1 and T=ceil(n/L). After T individual repairs,
switch only if another required repair is found. Scan every slot once under
its own leaf lock, using the same exact repair/bit-clear step. Replace its key
at the existing inverse position without sifting. During the scan the heap can
be unordered; the maintenance owner must make no root decisions. Finish with
bottom-up heapify, retaining the node/inverse bijection, and end this sweep.
At n=0 choose T=1; no leaf or heap node is inspected.

The coverage argument does not require a simultaneous whole-array snapshot.
Each refreshed leaf yields C_i>cutoff or the infinity sentinel. After its lock
is released, a writer either leaves C_i conservative or lowers the bound and
re-sets that leaf's dirty bit. Repairing another leaf cannot clear this bit.
Heapify permutes complete (slot,key) pairs and changes neither coverage nor the
fact that all captured finite keys exceed cutoff. No due-root drain is needed
after rebuilding. Overlapping writes to already scanned leaves may wait for the
next sweep; unchanged records already due at entry cannot escape the full scan.

Untriggered calls take O(ceil(n/64)+k log n) work with k<=T. A triggered call
has T individual repairs, n refreshes and O(n) heapify. Since TL<=n+L<=2n for
n>=1, total local work is O(n). At most n+T leaf inspections occur. A writer
can reinsert into a slot deleted during the prefix, so the bulk phase may remove
that slot again. **The original D+R<=n lemma does not apply to this variant.**
The retirement buffer uses O(r) records, r<=n+T, and drops them after both
maintenance and leaf locks are released. Lock waiting and arbitrary native
destructor cost remain outside the local-instruction bound.

The eager variant excludes all writers throughout the scan/heapify by the same
maintenance mutex. The deferred variant allows their leaf operations, preserving
dirty coverage as above. Neither variant adds a second index or per-update event
queue. The threshold is an untuned balancing heuristic; constants, latency and
overlap behavior require measurement rather than a claim of optimality.

## 5. A restricted coordination/read-work tradeoff

Suppose p producers can change only their private notification word, and the
cleaner must answer whether any producer has a due change. There is no shared
summary, scheduling side channel or stronger producer restriction. If the
cleaner does not inspect producer j's word, its observations are identical
between an all-clear state and a state with only j due. It cannot answer both
correctly. A worst-case no-due answer must inspect all p independent words.

This elementary indistinguishability result is restricted to the stated access
model. It is not a general dynamic-data-structure lower bound. It explains the
actual C2/C3 tradeoff: publish into shared aggregate metadata, inspect distributed
notifications, or relax the stated completeness. A physics analogy cannot make
the required information appear without an allowed communication path.

## 6. Work budgets and the next research boundary

For pending elementary work Q, arrivals A and service S, the conservation law is
`Q_next = max(0,Q+A-S)` when all work types are included. A fixed service budget
cannot bound Q under arbitrary overload, arbitrary native destructor cost or
an indefinitely held borrow. This falsifies C4's universal latency claim.

The useful surviving question is narrower: can a resumable maintenance pass
limit each call's local work while preserving a fair finite inventory across
calls? Naively restarting from the lowest dirty bit or the earliest renewed
heap root can starve other obligations. A proposed finite-cut algorithm must
state exactly which generation of the inventory it completes, handle new
arrivals separately, avoid counter wrap, and prove a bound in terms of that
finite inventory. It must include the cost of any per-slot progress state.

This is a next research question, not an implemented algorithm or novelty claim.
It cannot silently inherit full-store transactions or durable reclamation from
the component controls.
