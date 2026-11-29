# Discrete candidate freeze and rejection criteria

Date: 2026-11-29. This is a research log, not an originality claim. See the
fixed first-round audit and source ledgers before interpreting the candidates.

## Exact problem selected for executable investigation

There are `n` stable slots. Each contains either no record or an owned native
value and an optional integer deadline. The deadline domain is
`0..u64::MAX`, exclusive of `u64::MAX`, which is the index's infinity sentinel.
Observation instants may include `u64::MAX`. A record is visible iff its deadline
is absent or strictly greater than the observation instant. Reads borrow V;
replacement/removal may return its ownership. Callbacks execute once. A panic
before publication leaves the record unchanged. Physical destruction occurs
outside record locks. No arbitrary-key mapping, dynamic directory, transaction
or persistence semantics are supplied by this component model.

This restriction is deliberate and must accompany every measurement. It permits
falsifying coordination and maintenance hypotheses without hiding hashing,
allocator, transaction or WAL costs behind a new architecture name.

The concurrent computation model initially uses sequentially consistent atomic
words and blocking mutex/RwLock critical sections. Lock waiting has no finite
worst-case bound under an adversarial scheduler. Complexity statements count
completed local work separately from waiting, user callback and destructor cost.

## C0. Exact coarse state with small analytic residual

Proposed transfer: replace detailed state by density, conserved totals and a
small residual, inspired by coarse graining and analytic perturbation estimates.

Falsifier: `{a:1,b:0}` and `{a:0,b:1}` have the same count, sum and norm but
different exact reads. If a compression identifies them, an exact read cannot
be a function of the compression alone. Even an arbitrarily small numerical
error can cross a CAS or TTL predicate boundary. Keeping an exact residual can
restore semantics, but its storage and access costs must be included.

Disposition: reject as an exact-state replacement. Retain conservative summaries
only as certificates authorizing skipped work, never as approximate user values.
This is a direct elementary obstruction, not a new general information lower bound.

## C1. Local conservation / damping implies global consistency and short tails

Proposed transfer: independent local stable evolutions compose into a stable
global state, so local publication need not coordinate.

Falsifiers:

- T1 reads x then writes y; T2 reads y then writes z; T3 reads z then writes x.
  All reads see the initial state. Each key has a legal local history, but the
  transaction serialization dependencies form a directed cycle.
- An amortized sequence with n-1 unit-cost requests and one n-cost request has
  average cost less than 2 and unbounded maximum as n grows.
- Backlog `Q[t+1] = max(0,Q[t]+A[t]-S[t])` cannot stay bounded for arbitrary
  arrivals exceeding service. Moving resize/cleanup work off the user path
  does not remove it from this equation.

Disposition: reject the unconditional transfer. Conservation, local stability
and expected mixing cannot replace an execution-order or service-envelope proof.
The strict synchronous publication-before-observation persistence contract also
remains independent; no average invariant permits exposing an unsynced value.

## C2. Staged local minima with node-serialized repair

Maintain a binary tree of conservative deadline bounds. A leaf lock protects
its authoritative record. An internal node has an atomic bound and a small
mutex serializing changes to that bound.

For a new deadline below the leaf bound, the writer retains the leaf lock,
lowers the leaf bound, then gates **every** ancestor through its mutex and
lowers the ancestor if necessary. Only afterward is the new record published.
Increasing a deadline or deleting it may keep an old lower bound. A repair
locks only its own internal node, reads both child atomics and writes their
minimum. Leaf repair holds the leaf lock, reads current state, updates the leaf
bound, and repairs ancestors bottom up after releasing the leaf lock.

The global property is not merely that summaries bound presently live records.
The proof must also account for a pending lower bound and establish that an
available leaf's certificate completed its ancestor gates. An empty leaf with
an arbitrary low bound but infinity at the root otherwise defeats the fast path.

Counterexamples to explicitly test:

1. Root bound 5, children 100. Repair reads 100; writer stages deadline 10 and
   skips root synchronization because 5 <= 10; repair publishes 100. Due work
   is hidden. A value-only CAS or atomic_min does not register the update.
2. A writer stops at an unchanged internal minimum that belongs to another
   still-propagating writer. The root may not yet cover either one. A numerical
   value is not a certificate that propagation has completed.
3. Weak-memory root/leaf observations need a separate proof; this prototype
   will not silently replace SC with Acquire/Release.

Cost: a boundary-crossing write takes O(log n) internal gates; an extension
does not. Space O(n). A stale leaf may still require inspection even if no
record expires. The algorithm is blocking and can contend at the root.

**Prior-art finding before implementation:** Liu–Spear's 2011 Mindicator includes
node-locked and conservative variants and explicitly requires touching an
unchanged node. The proposed publish-last record integration is an adaptation,
not evidence of an original minimum algorithm. Implement only as a correctness
control and to establish the concrete costs left unresolved by round one.

## C3. Private maintenance index with an exact dirty inventory

Change the coordination representation instead of adding another min-tree.
Each leaf has an authoritative record, local bound, and one bit in a dirty
bitmap. One maintenance owner has an indexed heap with exactly one node per
slot. Its inverse-position map bounds metadata by live capacity, not renewal
history. Writers never mutate the heap.

If new deadline d is below the leaf bound, a writer under that leaf's lock
lowers the bound and ensures the bit is set before publishing the record.
It can skip the bitmap RMW if the bit is already set **because clearing that
bit is permitted only while holding the same leaf lock**. Different leaf bits
in the same word still use atomic fetch_or/fetch_and to avoid lost neighbors.
Extensions and deletions preserve the old certificate and need no notification.

A serialized sweep first takes a bitmap-word snapshot, locks each identified
leaf, checks its actual deadline, repairs the leaf bound and clears its bit,
then updates the private heap. It subsequently rechecks due heap roots under
their leaf locks. Deletion is based on the current record, not an obsolete heap
deadline. A writer acting after a scan must either preserve its freshly recorded
bound or set the bit again. Multiple collectors cannot overlap the clear-to-heap
update interval because the maintenance owner is exclusive.

**Promise:** no expired record present before the sweep, unchanged by an
overlapping mutation, can be missed. Each removed record is actually expired
at the supplied cutoff when its leaf is locked. This is not a linearizable
multi-record snapshot, a completion deadline, or immediate physical revocation.
Exact foreground reads remain independent of cleanup progress.

Potential benefit: repeated boundary-crossing updates of one dirty leaf coalesce
into one pending notification. No O(log n) parent locks in the writer.

Required falsifiers/costs:

- Clearing outside the leaf lock can erase a new writer's notification.
- Clearing a whole bitmap word can erase a different leaf's notification.
- Reading one word requires O(ceil(n/64)) baseline probes per sweep, even if
  there is no dirty leaf; a hidden global summary must not be assumed free.
- With k notified leaves and e due or stale heap roots, repair may cost
  O(ceil(n/64)+(k+e)log n), plus user destruction. Work moves to the cleaner.
- A renewal-heavy sequence can keep a stale heap root due; one correction per
  affected root is needed. Under unbounded concurrent earlier assignments, a
  draining loop may fail to finish; a bounded-sweep refinement may be required.
- Bit sharing can create cache-line contention. Deferred maintenance may
  improve foreground time while increasing sweep tails and retained memory.

Novelty status: unestablished. Dirty card tables, remembered sets, batched timer
maintenance and flat combining are required comparisons. A new use of an exact
inventory is not automatically a new data structure.

Post-freeze finding: direct Go/futures-timer/GC precedents were identified, so
this is a known-technique control. The feared unbounded due-drain loop above was
also **refuted for this precise private-heap protocol**: writers never lower heap
keys, and each repaired key leaves the due set, yielding D+R<=n per nonadaptive
sweep under eventual lock acquisition. Initial dense/stale evidence motivated
known adaptive full refresh/heapify controls, whose distinct bound is n+T.
See `THEORY.md`; retain the original concern as a falsified research hypothesis.

## C4. Bounded maintenance debt as a universal tail guarantee

Proposed transfer: choose a multiscale potential and spend a fixed repair budget
per update so all resize/expiry/reclamation latency becomes bounded.

Let Q be pending elementary tasks and an update create at most a tasks. A repair
budget b gives `Q' >= max(0,Q+a-b)` in the adversarial maximally productive
case. If a>b repeatedly, backlog diverges. If requests can retire n values at
once, executing n arbitrary destructors still costs at least their total work.
Holding a native borrow also allows an external reader to postpone ownership
transfer arbitrarily. A finite potential bound needs arrival/service/borrow
assumptions that the generic baseline does not provide.

Disposition: reject a universal wall-clock bound. Retain a useful restricted
question: can each maintenance call do a fixed number of index/leaf actions,
with explicit deferred work and a fairness/finite-input completion proof? This
must not be advertised as immediate reclamation or faster total work.

## Sequence frozen before measurements

1. Audit source-to-formalization scope and first-round failure evidence.
2. Model-check C2, including the two forbidden optimizations. Prove the safe
   protocol at the stated abstract machine level.
3. Implement C2 and C3 in safe std-only Rust with identical fixed-slot semantics;
   compare against a simple locked-leaf scan, not just a weak stale-event heap.
4. Differential/exhaustive lifecycle checks, ownership/panic checks, concurrent
   history witnesses, and adversarial shortens/renewals/sweeps come before timing.
5. Measure structural work separately from time. Shared-host timings are
   diagnostics; formal comparisons require independently controlled hardware.
6. If maintenance can be monopolized by concurrent updates, revise the actual
   algorithm and preserve the failing trace instead of hiding it with a timeout.
7. Keep all failed claims and raw small measurements. No production replacement
   or first-of-its-kind label follows from a component advantage.

## Follow-on questions after the strengthened measurements

These were added after the original C0–C4 freeze; they were not retroactively
claimed as preregistered performance hypotheses.

- **Per-record fairness and fixed phases:** exact-earliest selection can starve
  a stable due record when new earlier work is admitted between budget calls.
  Fixed private inventory/cursors restore restricted progress. See
  `NEXT_QUESTIONS.md` and `models/PHASE_INDEPENDENT_REVIEW.md`. Both the failure
  pattern and cooperative finite-work methods have direct scheduling/GC prior
  art; no originality claim follows.
- **Dynamic directories:** physical scan progress is not logical incarnation
  progress under arbitrary bidirectional relocation. Thirteen complete small
  graphs (136 states / 170 transitions) separate this failure, growth, exact
  TTL rechecking and identity-sensitive deletion. A fixed logical inventory is
  only a conditional control when capture and atomic resolution are assumed.
  Ctrie snapshots, split ordering, forwarding and GC supply strong known
  controls; `sources/DYNAMIC_DIRECTORY_PRIOR_ART.md` records their actual costs.
- **Transaction graph certificates:** exact backward summaries plus forward
  inequalities can certify global acyclicity, as in SSN/ESSN. All 4,165 graphs
  on up to four vertices were checked and independently recomputed. Removing
  transitive information to retain only one-hop minima accepts a three-vertex
  cycle. This is a refutation of the proposed simplification, not a defect in
  the published protocols and not a new potential-based concurrency algorithm.
  Static complete-graph correctness leaves publication, opacity, once-only
  callbacks, native ownership and durability unproved. See
  `sources/TRANSACTION_CERTIFICATES.md` and its independent review.

None of these follow-on controls justifies another production container or a
claim of original improvement. The next gate is a concrete new guarantee with
all coordination, retained storage and lifecycle work charged against the
stronger known alternatives.
