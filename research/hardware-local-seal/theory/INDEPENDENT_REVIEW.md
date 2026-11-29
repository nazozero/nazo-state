# Independent review: from local logical seals to paid hardware effects

Parent: `35379f847c97405391c0cd38ada2b287a19476a8`, Issue #25.
Reviewed directly: `theory/LOCAL_SEAL.md`, `FIXED_GROUP_CELL.md`,
`LIFETIME_INFORMATION.md`, `prototype/src/seal.rs`, and the parent's wrap
negative control. The parent files and branch are unchanged. This review did
not inspect #19's live work.

## 1. Accepted parent result and the first hardware question

The parent scalar construction has an actual atomic `u64` containing
`base16/delta16/generation31/seal1`. One serial writer installs each changed
cell once under a fresh generation. A changed observable row contains the
final sealed cell. All other intermediate rows either cancel the residual or
decode the pending residual away. On a fixed footprint, two equal SC
collections cannot conceal an intervening cell write before generation
exhaustion. These premises establish the parent's coherent local decoder.

The mathematical saving is real: the final data installation also commits;
there is no separate shared phase word or postcommit settlement. It does not
imply a physical synchronization saving. In particular, the published Rust
prototype uses `SeqCst` stores throughout, even though no RMW operation is
expressed in Rust. Generated instructions, cache-line ownership and retry
traffic have to be measured separately.

The first useful question is therefore whether the *single-writer total
installation order* already supplies enough cross-cell visibility to avoid
SC on every store. The following lemma gives a positive, restricted answer.
It is a new derivation for this research, using standard release/acquire
rules; it is not a claim to invent release/acquire, double collection or
atomic snapshots.

## 2. Release-prefix collection lemma

### 2.1 Precise premises

1. One writer performs all installations in a total sequenced-before order
   `W1, W2, ...`. Initialization precedes sharing the object.
2. Every installation is a `Release` store of the **entire** packed cell.
3. No cell ever repeats a packed value during the admitted lifetime. The
   parent's fresh increasing generation establishes this; wrapping it does
   not.
4. The reader's first collection loads every cell in its fixed footprint
   with `Acquire`. It completes **all** first loads before validation starts.
5. Validation loads can be `Relaxed`. Equality compares the complete packed
   cell, not just decoded values or truncated generations.
6. The decoder consumes only the accepted first collection. Native access is
   not performed speculatively before protection and validation.

These premises admit arbitrary reader pauses and multiple completed repairs
between its loads. They do not admit unsynchronized writers, changing
footprints or silent generation reset.

### 2.2 Statement

Every accepted collection equals the projection of a prefix of the single
writer's installation order onto the reader's footprint. Thus the parent's
coherent-state decoder applies to it, including prefixes during a pending
repair.

### 2.3 Proof

Associate each first-collection word with its exact source store. Uniqueness
of packed values means an equal validation load must read from the same store.
Let `Wm` be the latest source store in writer order among the first loads. If
all sources are initialization, their collection is the initial projection
and the result is immediate.

The first load that reads `Wm` is Acquire, and `Wm` is Release. Therefore `Wm`
and every earlier writer installation happen before **every** validation
load. Consider any footprint cell `c`, and let `Wj` be its latest installation
at or before `Wm`, or its initialization if none exists. Write-read coherence
requires the validation load of `c` to read `Wj` or a later installation of
`c`. Its source is equal to the first load's source by packed-value uniqueness.
That first source is at or before `Wm` by its definition, and `Wj` is the
latest such write. Consequently the source is exactly `Wj`. This holds for
every footprint cell, so the collection is exactly the writer-prefix
projection after `Wm`. QED.

The release load/store bridge imports history; it does not require the
reader to load or store an extra global frontier. Choosing `Wm` is a proof
device, not an executed scan of writer metadata.

### 2.4 An optional one-fence reader

The same proof applies to:

1. First collection: all `Relaxed` loads.
2. One `fence(Acquire)` after the complete first collection.
3. Validation: all `Relaxed` loads, then exact equality.

The release store `Wm` synchronizes with the Acquire fence through the
first load that reads `Wm`, as specified by C++20 `atomics.fences/4`.
Every validation is sequenced after that fence. All other proof steps are
unchanged. This is a candidate for comparing one barrier with several
acquire loads on a weak-memory CPU; it is not assumed faster there. On a
particular x86 compilation both may have identical hardware instructions.

A degree-one row needs only one Acquire load: it already has a coherent
atomic snapshot. This is a separate specialization of the fixed decoder,
not permission to remove validation on two- or three-cell rows.

### 2.5 Single-object history theorem and its contract

The prefix result extends to a consistent history, not merely isolated valid
reads. State the history contract explicitly: every required non-overlap edge
from one operation's response to a later invocation is represented by
happens-before. This includes one thread's successive calls and cross-thread
calls ordered through a mutex, thread join or release/acquire communication.

For a successful read `R`, its exact source words define a **compatible
prefix interval** `I_R=[a_R,b_R]`:

- `a_R` is the maximum source-store rank among its first collection.
- `b_R` is one less than the first later writer installation that overwrites
  any selected footprint cell, or infinity if no such installation exists.

Uniqueness means the projection equals the collected words exactly on this
interval. The prefix lemma proves `a_R<=b_R`.

If a read `P` happens before `R`, its Acquire of source `Wa_P` imports that
writer prefix before R's loads. Write-read coherence prevents R's footprint
from being older than that prefix. Therefore `a_P<=b_R`. If a completed writer
operation happens before R, its final seal rank `c` similarly satisfies
`c<=b_R`. Conversely, if R happens before a writer operation starts, no source
of R can be from that operation or a later installation: such a source would
create a happens-before cycle through the single writer's program order.
The same argument applies to every predecessor of R by transitivity.

Choose R's prefix as the maximum of `a_R`, source lower bounds from its
happens-before predecessor reads, and commit ranks of its happens-before
predecessor completed writes. Every term is at most `b_R`, so this choice
belongs to `I_R`. Choices are monotone along all required predecessor edges.
Order reads by these chosen prefixes, resolving ties in any order compatible
with happens-before, and place each writer operation at its sealed commit.
A prefix during repair g decodes to the logical state before g's commit;
after its seal it decodes to the next logical state. Thus this total order
is a legal single-object history and respects every required non-overlap
edge. State-preserving no-op writes can be inserted in writer order without
changing any read result. This proves single-object linearizability under
the stated synchronization-respecting history contract.

There is no requirement that different calls return numerically increasing
values; user updates can intentionally decrease them. The monotonic object
is the *compatible writer prefix*. A later read of an unchanged row may have
an older `a_R` yet its compatibility interval still contains the newer prefix.

This is a Rust/C++ happens-before proof, not the parent's SC proof of a
literal common interval between the two physical scans. Purely external
wall-clock ordering without any corresponding language-model edge is outside
the theorem's stated history contract; it is not evidence that a tested RA
execution is incorrect. As with other weak-memory algorithms, stronger
compositional or physical-clock claims require an explicitly stated execution
model. The restricted checker below has no response events and verifies only
the prefix lemma, not this additional history-placement proof.

Keep the SC parent as the fixed reference and name the weaker variant in
experimental results. Both the prefix and history arguments apply to the
fixed-group matrix when its writer is serial, installations all Release,
rows complete and packed versions unique. Neither transfers to uncoordinated
writers simply because the shared cells remain atomic.

### 2.6 A specific invalid weakening: Release only the final seal

Use the parent's tree, initial zero values, and query visible vertex `v1`,
whose cells include `e0=(root,v1)` and `e3=(v1,v4)`. The third incident cell,
if present, stays zero.

1. Complete `v4 <- 1`: `e0=(0,1,g1,0)`, `e3=(0,1,g1,1)`.
2. Begin `v4 <- 0`, installing only `e0=(1,1,g2,0)`.
3. A reader obtains new `e0` and initial `e3` in both collections.

If only sealed stores are Release, the new unsealed `e0` has no release
edge. Both observations of `e3` can remain at initialization in the weak
reads-from model. Both collections compare equal, but the decoder returns
`1`; vertex `v1` is `0` throughout. This is a ghost value.

With **every** installation Release, observing `e0/g2` imports the earlier
`e3/g1` write before validation. Validation cannot return initial `e3`, so
the attempt is rejected. This is the exact reason the prefix lemma cannot
silently be replaced by a final-store-only publication argument.

### 2.7 Restricted finite control

`scripts/prefix_model.py` enumerates reads-from choices for two collections
over three small fixed writer traces. It checks per-cell read-read coherence
and the writer-prefix imports of the selected synchronization edges. It
compares all-Release/first-Acquire, all-Release/one-Acquire-fence, seal-only
Release, and fully Relaxed variants. The first two must never accept a
nonprefix projection; the latter two preserve negative witnesses.

This is a deliberately small independent model of the lemma, not Loom,
GenMC, herd7, a complete C++ axiomatic checker, or a hardware execution. The
report must never label its counts as exhaustive Rust weak-memory coverage.

## 3. Minimizing written cells does not minimize written cache lines

The parent's fixed-group theorem gives

`q_epsilon = (q0 XOR epsilon*p, epsilon)` for nonzero `epsilon`,

with exact store count `1 + F + |S| - freq(epsilon)`, where `S={e:p_e=1}`
and `F` counts nonzero fixed coefficients outside `S`. Choosing the nonzero
mode minimizes cell stores within that fixed family.

### 3.1 A line-weighted objective in the same family

Fix the cell-to-cache-line mapping. Let `ell_f` be the line containing the
final group cell. Let `A0` be the union of `ell_f`, lines containing an odd
cell in `S`, and lines containing a nonzero fixed coefficient outside `S`.
Assign each line a fixed nonnegative cost `omega_l`, and let `alpha>=0`
be the per-store cost. Consider the explicit surrogate

`C(epsilon) = alpha * stores(epsilon) + sum_l omega_l * [line l is written]`.

A line `l` can disappear from the write footprint for a nonzero epsilon
exactly when all the following hold:

- `l != ell_f`;
- every cell outside `S` on `l` has `q0_e=0`;
- `l` contains at least one cell in `S`;
- every `q0_e` on its cells in `S` equals that same `epsilon`.

Call such a line removable with value `epsilon`. The conditions are both
necessary and sufficient: a touched line is avoided precisely when every
coefficient on it becomes zero, and each odd coefficient becomes zero
precisely at its own `q0_e`.

Define `H(epsilon)` as the sum of weights of lines removable with that value.
Then, exactly within this frozen objective,

`C(epsilon) = C0 - alpha*freq(epsilon) - H(epsilon)`,

where `C0=alpha*(1+F+|S|)+sum_{l in A0} omega_l` is independent of epsilon.
The minimizing parameter maximizes `alpha*freq(epsilon)+H(epsilon)`, not
necessarily `freq(epsilon)` alone. Construction of the candidate histogram,
line mapping and weights is additional work; there is no free optimizer.

### 3.2 A realizable counterexample to ordinary mode selection

Use the parent's arithmetic tree with visible vertices `1..9`, group leaves
`G={4,5,6,7,8,9}`, and deltas `[1,1,1,1,2,2]` on those leaves. Each sibling
pair has equal deltas, so all three root-cut corrections are zero and all
six leaf edges have `p=1`. Place the four delta-1 cells on line A, the two
delta-2 cells on separate lines B and C, and the final group cell on D.
Padding and/or permutation needed to realize this placement is charged.

| Parameter | Tree stores | Total stores | Written lines |
|---|---:|---:|---:|
| epsilon=1, ordinary mode | 2 | 3 | 3: B,C,D |
| epsilon=2 | 4 | 5 | 2: A,D |

With equal line weight `omega`, epsilon=2 wins the surrogate exactly when
`omega > 2*alpha`. `prefix_model.py` checks this realizable example and small
coefficient/partition instances of the objective identity.

### 3.3 Limits and the actionable hypothesis

Real cache-coherence cost is not constant per written line. It depends on
sharers, ownership, topology, reader access rates, write combining and timing.
The formula is an exact optimizer of a declared surrogate, not an exact CPU
model. A line containing all `K` group member cells and the seal is always
written, so the line term is constant there and the objective reduces to the
parent's store-count choice. The new parameter choice matters only as the
representation spans lines or workloads create unequal sharing costs.

Testable hypothesis: on a multi-line group with hot readers, a parameter
that writes fewer heavily shared lines can beat the minimum-store parameter,
despite extra local stores. Compare both under the same layout, request
stream and semantics; report total instructions, retries and counters when
available. Conversely, on private L1-hot lines, extra preparation and stores
may dominate and reject this optimization for that regime.

The useful mathematical extension is the explicit interaction between the
kernel parameter and *physical support*. It does not assert worldwide
priority for weighted sparse representation or histogram minimization.

## 4. Finite generation: ordering and ABA are separate failures

The parent already contains a modulo-two wrap counterexample. Wrapping is
unsafe even for a coherently paused reader: numerical `max(generation)` can
mistake an old generation for the newest one. Independently, repeated packed
words can make equal collections hide intervening writes. A modular order
does not automatically solve the second problem, and a larger tag merely
extends the finite horizon.

A conservative positive reset construction is:

1. Close admission to a defined generation domain.
2. Wait for all already admitted readers/writers in that domain to leave.
3. Fold the complete committed representation to `base`, set all its deltas,
   generations and seals to the initial convention, and reset the private
   generation counter.
4. Reopen admission only after the reset is visible to entrants.

Reset costs a domain scan and potentially unbounded waiting for a paused
reader. It is safe only if no reader can keep an old footprint or native
borrow beyond its admission guard. A per-domain lock is a straightforward
reference; a cheaper admission handshake needs its own proof and measurement.

In particular, **Release announcements plus Acquire observations do not
automatically implement that handshake**. The store-buffering pattern is:

| Entrant | Resetter |
|---|---|
| active.store(true, Release) | gate.store(closed, Release) |
| gate.load(Acquire) reads old open | active.load(Acquire) reads old false |

No synchronizes-with edge connects either new store to the other side's old
load; both can proceed. If this permits entry and reset simultaneously, it
is unsafe. An all-SC ordering of these four operations excludes that cycle,
but pays the corresponding instructions and coherence traffic. Any proposed
cheaper protocol must remove the witness under its actual language model.

Line-local or owner-local domains can limit how much resetting disturbs.
Their closure must include every row whose footprint can retain affected
versions; calling them local is not proof that the dependency set is small.

## 5. Native values, stable borrowing and memory pressure

The parent's lifetime indistinguishability argument remains applicable:
writer-only residuals cannot reveal when a silent reader finishes using an
old native object. Correct scalar publication cannot authorize dereferencing
a reclaimed object. A final validation failure cannot repair an earlier
invalid dereference.

A useful early *bounded* Rust experiment can use an immutable stable arena
with exact finite handles and retain objects until the arena is destroyed.
Publish each object's initialization before its Release handle installation.
The prefix acquire then covers initialization of a selected handle, including
initialization imported through a later folded base. This allows arbitrary
native `T` and stable borrowed access without copying its bytes, but its
retention cost grows with published identities and capacity exhaustion must
be explicit. It is not a reclamation result.

Moving ownership into a stable allocation before publication is compatible
with this scheme. Moving that allocation after readers receive `&T` is not.
If only the directory moves, readers still need a directory/layout lifetime
guard and a coherent method to discover the new footprint. `Arc` is a useful
reference owner, but constructing an `Arc` from an unprotected raw pointer
after loading a handle would retain the same acquisition gap.

For a reclaimed implementation, compare explicit guard lifetimes and count
their true work: admission stores/RMWs, per-reader slot lines, scan work,
retired bytes, maximum age, and time blocked by a deliberately paused guard.
No average throughput improvement compensates for omitted native lifetime
semantics. Test a long paused reader while replacements allocate real
variable-size payloads; bounded retained-memory claims require evidence about
object identities and byte sizes, not only scalar generation counts.

## 6. Multiple writers and dynamic layouts

Independent owner planes preserve the parent's result only because each
plane has its own serial writer and generation order. The decoder must never
take a maximum across unrelated owner generations. In a shared plane,
different writers can overwrite cells from each other's incomplete repair;
the assertion that every smaller generation has committed then fails even
if each store is atomic. CAS on the final seal alone cannot restore lost
path information.

For hardware experiments, a small lock that serializes preparation and
installation in one plane is a valid multi-producer reference with disclosed
serialization. It is not an original multiwriter admission algorithm.
Potential new protocols must specify ownership of every path cell, conflict
discovery, stalled-writer behavior and the point at which a prepared FnOnce
result becomes irrevocable. Measure logically disjoint updates that overlap
only in representation cells: those are the representation's real conflict
cost, not application conflicts.

Layout changes also affect the theorem directly. A reader using an obsolete
row can miss the seal that makes its query interpretable. A layout root,
membership epoch or retained immutable layout can supply that missing
information; its lookup, lifetime, validation and hot-line traffic belong in
both the proof and the experiment.

## 7. Panic, synchronous persistence and recovery

The parent's `Drop for Repair` finishes all remaining installations and the
commit. That is a concrete **finish-on-drop** policy. It ensures a partially
installed generation is not reused, but it is not an abort-on-panic guarantee.
`mem::forget` intentionally leaves the writer blocked against future repairs.
These semantics must be named before comparing it with transaction APIs.

For sync-before-publication, the minimal event order is:

`prepare exact new state -> persist recovery record and required payloads ->
durability acknowledgement -> begin shared installations -> sealed commit`.

Every fallible allocation, user callback and log synchronization should finish
before the first non-revertible shared installation in this simple grammar.
Then finish-on-drop can commit only an already durable intent. If log sync
fails, visible state remains unchanged. Running a user callback twice to
recover from retry would violate FnOnce semantics and is not admitted.

An irrevocable durable intent must have a defined recovery rule. The simplest
single-writer rule replays each complete durable intent exactly once in log
order. A crash after durable intent but before volatile seal may recover that
operation; its invocation was pending and could legally take effect. A crash
after seal may not lose it. If the API instead promises that an unsealed
operation never survives, a separate durable commit decision and its ordering
cost must be added. These are different declared contracts.

Generation counters can restart after a process crash only because no old
in-process reader survives and the recovered representation is rebuilt
consistently. That does not permit live-process tag reuse with paused readers.
Native addresses are not recovery identities: durable object records need
stable IDs and reconstructed allocations. Record lengths, checksums, torn
tails, duplicate replay, durable checkpoint installation and truncation order
must be specified before a recovery implementation is accepted.

Keep three evidence levels distinct: an abstract crash-prefix model, a
subprocess kill/restart test on the current filesystem, and power-loss tests
on a stated persistence domain. `sync_all` timing alone does not validate
power-loss durability, and modeled completion is not an executed disk sync.

## 8. Prior art and primary memory-model sources

- Rust atomic module: <https://doc.rust-lang.org/std/sync/atomic/index.html>.
  It states that Rust follows C++20 atomic rules without consume and explains
  the access/object translation. Live documentation was 1.100.1 when read;
  experiments remain pinned to Rust 1.100.0 as requested.
- C++20 draft N4861, `intro.races`:
  <https://timsong-cpp.github.io/cppwp/n4861/intro.races>.
  Paragraphs 15–18 give the four coherence constraints used in the proof.
- C++20 draft N4861, `atomics.fences`:
  <https://timsong-cpp.github.io/cppwp/n4861/atomics.fences>.
  Paragraph 4 supplies the store-to-Acquire-fence rule used above.
- Afek et al., *Atomic Snapshots of Shared Memory*, JACM 40(4), 1993:
  <https://groups.csail.mit.edu/tds/papers/Shavit/JACM93.pdf>.
  Double collection and bounded snapshot techniques are established prior
  art; this review does not claim to originate them or to implement their
  wait-free construction.

The independent derivations above are deliberately separated from hardware
claims. They provide experiments with precise alternatives: per-store SC vs
release-prefix synchronization; minimum cells vs minimum weighted lines;
and silent borrowed scalars vs paid, lifetime-safe native access.
