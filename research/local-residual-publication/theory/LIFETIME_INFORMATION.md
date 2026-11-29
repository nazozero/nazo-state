# What the residual knows about an immutable borrow

Issue #25. Scope: the fixed-tree, hidden-root replacement in
`OBSERVABLE_BOUNDARY.md` and `anchor.rs::Writer::begin_replace`, plus a new
finite mathematical lifetime model. Only this research directory and the
fixed parent `e4743a0748e783bebbd7746edddb78c878ee7ef4` were used. No other
live research was inspected.

**Finding.** The current residual/anchor representation determines a
linearizable scalar locator value. With completely silent readers, it
cannot also determine which previously returned native borrows remain
alive. This is missing observable information, not a defect in the
publication proof. A bounded lease multiset can be encoded algebraically,
but acquiring and releasing it are new observable state transitions with
real storage, communication and publication costs.

## 1. Distinguish four events

Fix immutable native objects with exact handles and stable addresses. A
visible row contains a handle or absence; root 0 is the hidden balancing
coordinate and is never a native handle. Distinguish:

1. A locator read chooses handle `h` at a linearization point.
2. A native borrow becomes authorized and can dereference object `h`.
3. A replacement makes `h` no longer visible in a row.
4. The last authorized use of `h` ends, after which destruction may become
   safe if no other ownership or publication obligation remains.

The anchor proof establishes event 1 and atomic locator replacement at
event 3. Its common frozen interval can end before the read returns, and
does not extend an object's lifetime to event 4. The retained immutable
arena control establishes validity by keeping the entire arena alive; it
does not derive lifetime from the scalar residual.

The parent audit already records this semantic separation in
`lifecycle/CLAIM_LEDGER.md`, claim LC-A2, and `CONNECTIONS.md`, edge E10.
The present result specializes the information question to the new
residual/anchor state rather than claiming a new ownership law.

## 2. An exact indistinguishability witness for this representation

### Assumptions of the negative result

- The collector/writer may inspect every current edge word, retained base
  and delta, generation, anchor address, hidden coordinate, its own private
  state, and native allocation contents. These are all charged observable
  state; the result is not obtained by hiding existing metadata.
- A locator read, retaining the resulting immutable borrow, and ending
  that borrow perform no shared lifetime write or other observation
  available to the collector. There is no external owner count, registered
  session state, stack scan, runtime tracing, acknowledged last-use message,
  or equivalent lifetime observation. Such mechanisms change the premise.
- A reader can pause for an arbitrary interval. Destruction makes its
  previously borrowed object unavailable; an independent owner that keeps
  the object alive would also change the premise and must be counted.
- The objective being tested is an exact reclaim-now distinction, or safe
  reclamation progress after borrowers finish without further observed
  events. Merely retaining every old object is allowed by safety alone.

### Two histories

Initially visible row `v` holds `h`. A reader obtains a valid immutable
borrow of its still-live object. The writer subsequently replaces `v` by
another handle `k` using the same path, delta, fresh generation and final
anchor store in both histories.

| Event | History A | History B |
|---|---|---|
| Reader obtains `h` | Same locator observations and borrow | Same locator observations and borrow |
| Before replacement | Reader pauses, retaining the borrow | Reader performs its last use and ends the borrow |
| Writer replacement | Same complete `h -> k` operation | Same complete `h -> k` operation |
| Collector-visible state | Exact same words, tags, hidden root and writer state | Exact same words, tags, hidden root and writer state |
| May destroy the last native owner of `h` now? | No | Yes, assuming no other owners or obligations |

Ending a borrow is silent by assumption, so the two complete observable
states are identical. A deterministic collector must make the same
decision; immediate destruction is unsafe in A, while retaining in both
does not distinguish the newly eligible object in B. The same argument
couples identical random choices for a zero-error randomized decision.

No new edge residual, larger generation, or more precise anchor validation
can distinguish these histories unless its contents depend on a newly
observed lifetime event. All of those current fields are functions of the
same writer history. Old handle bits remaining in a base/delta identify
possible former values, not whether a particular borrower still uses one.

This is **not** an impossibility theorem for lock-free reclamation, a
requirement for a reader RMW, or proof that every native read needs a fresh
announcement. A surrounding registered session, a statically retained
arena, an independently owned object, restricted borrow duration or a
different observable protocol can supply information outside this model.
Their costs and admissible histories must then be part of the construction.

## 3. One silent borrower can force retention of many objects

Consider `K` distinct immutable objects successively published and removed
from one visible row, followed by the same final visible state. For each
`i in {1,...,K}`, choose a history in which the one reader borrowed object
`h_i` while it was visible, then paused until the end. Its memory reads do
not alter the writer's state. The final writer observations are identical
for all K histories, even though only one object is actually borrowed in
each history.

To be safe for every such history, a collector using only those
observations must retain all K objects (or an independently counted owner
must retain them). If it destroys `h_j`, history j is a counterexample.
Thus a bound of one concurrent silent borrower does **not** yield a bound
of one retained retired object without identifying that borrow or otherwise
restricting the history. For unequal native object sizes, the retained-byte
obligation is the sum of these K objects' actual sizes.

This is a finite adversary for every admitted K before the handle and
generation capacities exhaust. It is not an assertion of literally
infinite memory in the finite prototype. Refusing further replacements,
waiting for an externally observed quiescent event, or retaining all
objects until a known scope ends can be safe alternatives; they change the
progress/capacity contract and must be stated explicitly.

## 4. Returned-borrow counts alone miss the acquisition gap

Another minimal history is:

```
reader reads old scalar handle h
writer publishes replacement k
collector sees no already granted borrow and destroys h
reader attempts to obtain/dereference a native reference through h
```

A later scalar validation failure cannot undo an already invalid native
access. Therefore a construction must protect the acquisition interval
before permitting dereference, or reselect the handle after protection is
established. A record of only borrows that have already been returned to
callers is not sufficient by itself.

Conversely, a scalar copied handle is not automatically a native borrow.
An API may return a handle without authorizing arbitrary later dereference.
The positive finite construction below grants a borrow before exposing its
native access capability and makes delayed requests select the current row,
rather than trusting a privately cached old handle.

## 5. How much missing information must an exact summary distinguish?

Let M exact object identities be possible and at most B distinct objects
be protected at once. If all such protected subsets are reachable and the
summary alone must answer exact eligibility for every removed handle, it
must distinguish at least

```
sum_(j=0..min(B,M)) binomial(M,j)
```

states. Two different subsets have a handle in their symmetric difference;
its eligibility answer differs. The minimum bit count is the ceiling of
the base-two logarithm of that number. Any free side information capable
of distinguishing the subsets must be included in the summary state.

If multiple outstanding leases may protect the same object and future
`release(h)` actions must be interpreted exactly, mere set membership is
not a complete future-compatible state. Counts one and two both protect
`h` now, but one release leaves different eligibility. For anonymous valid
acquire/release-by-handle commands with total multiplicity at most B, the
number of possible count vectors is

```
binomial(M+B, B).
```

Any two different count vectors can be distinguished by releasing the
minimum of their counts on a differing coordinate and testing whether it
is still protected. The release prefix is valid in both worlds. Thus an
exact future-compatible state must distinguish these vectors too, unless
separate per-reader/ticket information already does so.

These are information bounds in explicitly stated finite state models,
not synchronization-access lower bounds. In particular they do not say
the information must occupy a descriptor, a separate heap allocation, one
word per reader, or one RMW per borrow.

### Why the current XOR balance is not that summary

- Two leases of the same handle cancel in a parity-only XOR, just as zero
  leases do, although their destruction constraints differ.
- Adding a total count still does not encode the protected identities:
  `{1,2}` and `{4,7}` both have count two and XOR three, but handle 1 is
  protected only in the first case.
- The current hidden coordinate balances **visible locator values**. It
  does not change when a silent borrow starts or ends, so it supplies none
  of the missing lifetime distinctions even before these sketch collisions
  are considered.

The counterexamples reject these specific summaries. They do not reject
all bounded algebraic encodings of a bounded borrow set.

## 6. A bounded algebraic representation of outstanding leases

Fix an injective code `c(h)` for M exact handles in a finite field F with
at least M elements. For a multiset L of at most B granted, unreleased
leases, define the monic polynomial

```
P_L(z) = product_(lease l in L) (z - c(handle(l))).
```

The empty polynomial is 1. Its padded coefficient vector uses B+1 field
symbols; the leading nonzero coefficient determines its degree and is one.
Equivalent degree-plus-lower-coefficient layouts can be considered, but
their bits must be counted.

Classical polynomial root and unique-factorization properties give:

1. `P_L(c(h))=0` iff at least one lease protects h.
2. The multiplicity of that root is the number of leases protecting h.
3. Multiplying by `(z-c(h))` acquires one lease; exact division by that
   factor releases one. Neither operation loses duplicate-handle counts.
4. Equality of monic polynomials is equality of the complete coded lease
   multiset. The required injectivity is over exact object identities,
   not merely hash residues or an allocation address after reuse.

This is a classical exact multiset encoding, **not a newly claimed memory
reclamation algorithm**. A direct update or membership evaluation costs
O(B) field operations and the representation uses O(B) field symbols.
There is no asserted advantage over direct finite slot/count information.

For example, over F5 two leases of handle 1 give
`(z-1)^2 = z^2+3z+1`, not the empty polynomial. Releasing once leaves
`z+4`, so handle 1 remains protected; releasing twice leaves 1. A small
independent check for M=4, B=2 is described in Section 10.

## 7. A finite grant construction with a complete acquisition boundary

This section is a theoretical finite-command construction, not the
implemented Rust borrow API. It makes the missing events explicit instead
of assuming that coefficient changes alone solve concurrency.

### Fixed capacities and complete state

- N visible rows, one hidden balancing row, at most R registered readers,
  and at most one outstanding native lease per reader; B<=R is the total
  admitted-lease limit.
- A finite set of immutable native objects with stable addresses and exact
  handle codes. A retired code is not reused in this first construction.
  Object payload bytes are not encoded or copied by the locator.
- For each reader, a bounded fresh command/lease sequence and a request
  slot. Requests contain identity, sequence, action, and row or lease
  ticket. Every reader has at most one unacknowledged command, so a new
  request cannot overwrite a pending one. Sequence exhaustion stops before
  reuse, as in the locator's generation rule.
- An exact per-reader grant table records a current ticket and handle or
  empty/rejected response. This identity/response information is additional
  state; the polynomial does not replace it. Its handle multiset equals L.
- The B+1 polynomial coefficients, grant-table coordinates and visible
  locator coordinates can be scalar rows of one **preallocated augmented
  tree**. Fields that do not fit one scalar occupy a stated number of rows.
  The hidden coordinate balances their complete scalar representation.
- Exactly one service writer accepts and prepares grant, release and
  replacement commands. Request publication/response notification and
  writer polling are communication work, not free synchronization.

The grant table already contains enough information to enumerate L. The
polynomial is a derived algebraic representation and may be redundant or
slower in this first construction. No net compression claim is made.

### Grant a borrow

1. The reader publishes a fresh `Borrow(row)` request and waits; it does
   not dereference a cached scalar handle.
2. The sole writer selects the request, checks the reader/ticket state and
   capacity, and selects the **current committed** handle h in that row.
   Absence or full lease capacity produces an explicit response without a
   native lease. Other service commands do not interleave this preparation.
3. For a successful grant, prepare the exact table entry and
   `P_new=P_old*(z-c(h))`. Publish the coefficient changes and grant entry
   together using the prepared multi-state anchor construction. An exact
   scalar field coding is used; the field's arithmetic need not be the
   tree's XOR, because each old/new coefficient is prepared before its
   XOR difference is encoded.
4. Only after observing the matching committed grant does the reader
   obtain the native access capability for h. The polynomial already
   contains its lease before any native dereference is authorized.

The successful grant's anchor store is the borrow-acquisition linearization
point. A reader paused before seeing its grant consumes protection and
capacity but cannot create a pin-after-free gap. If a replacement was
processed before the request, the grant selects the later current handle;
it never legitimizes the requester's stale private copy of h.

### Release a borrow

1. The reader performs its final native use, relinquishes that capability,
   and only then publishes `Release(ticket)`. It may not use the object
   afterwards. A proposed Rust interface must enforce this with a
   non-cloneable guard or an equally explicit ownership rule; it is not
   inferred from the scalar code.
2. The writer validates the ticket against the exact grant table, prepares
   an empty grant and exact division by `(z-c(h))`, and publishes both in
   one anchor update. A duplicate or stale release cannot remove another
   reader's factor.
3. Only after release publication may the collector use the updated
   polynomial to permit destruction.

A delayed release is conservative: its factor still protects the object.
No wall-clock release or fairness guarantee is assumed. A reader that
never releases can occupy one of the finite B slots forever; further
grants can be rejected or wait. That capacity/progress restriction is
explicit, not a wait-free borrow claim.

### Destruction condition and invariant

Within this finite model, after a service transition completes, an object
may be destroyed only if it is absent from **all** visible rows, is not
being prepared/published by the writer, and `P_L(c(h)) != 0`. Multiple rows
can refer to the same handle, so absence from just the replaced row is not
sufficient. A direct exact scan of all N visible rows is a valid O(N)
first construction; any faster visibility count is another charged index.

Inductively, every native use has a matching granted lease whose factor
has not been released. The grant adds that factor before permitting use;
the release removes it after the final use. A locator replacement changes
visibility but does not remove lease factors. The destruction condition
therefore excludes every object that an authorized reader can still use.
Pending requests that have no grant hold no native capability and select
their row only when serviced. These facts cover both acquisition and final
use boundaries.

This is a safety proof for the stated well-formed command and capability
model. Request-slot bit packing, response snapshots, sequence matching,
fair service, failure handling, and a safe Rust guard implementation are
unexecuted construction obligations. They cannot be reported as an
implemented concurrent allocator merely because the polynomial identities
and prepared-anchor publisher exist.

## 8. Costs and a finite retention bound

The added information is real:

| Resource | First finite construction |
|---|---|
| Lease polynomial | B+1 field symbols, with exact coefficients |
| Reader/ticket state | R exact grant entries plus fresh bounded sequences |
| Communication | R request slots, explicit request/response observations and writes |
| Native objects | Stable allocations; no payload cloning or XOR |
| Grant/release preparation | O(B) field work plus identity/table checks |
| Destruction visibility check | O(N) direct exact row scan unless another index is supplied |
| Publication | Actual changed coefficient/grant rows, their tree-edge increment support, anchor discovery and any required settlement |
| Writer service | Serialized grant/release/replacement commands; polling or other admission cost is counted |

There is no claim that a borrow/release remains a one-path L-store update.
It can change many polynomial coefficients and grant fields, so the
prepared-batch cost depends on its actual support. Adding their rows also
changes the preallocated tree size and packing inequalities. In particular
16-bit native handles do not imply 16-bit polynomial coefficients for an
arbitrarily chosen field; choose exact finite parameters that fit the
atomic layout or account for a wider representation.

If at most N distinct objects are visible and at most B leases are
outstanding, retaining visible objects and lease-protected retired objects
requires at most N+B distinct published objects, plus whatever private
staging allowance is explicitly admitted (one additional object for a
one-object replacement stage). This contrasts with Section 3's silent
reader adversary: the lease information identifies which old objects need
retention. The bound is on objects; byte usage is the sum of their actual
sizes, or at most `(N+B+1)*Vmax` only when an explicit maximum object size
Vmax is assumed.

Fresh exact codes may be exhausted even when some object bodies have been
freed. Reusing an allocation address or handle is a separate identity
problem. A later slot-plus-allocation-generation encoding must preserve
injectivity throughout every admitted old request/borrow history and
account for its finite wrap horizon; current scalar generation tags do
not supply that proof automatically.

## 9. What can be unified, and what cannot be obtained for free

The same tree/anchor publication machinery can carry both locator rows and
an explicitly encoded finite lease state. It can atomically change a
grant and its algebraic protection certificate. This is a precise
parameterized sense in which the mathematical representation can be
extended to lifetime information.

It does not follow that the **existing** finite spatial residual already
contains that information. Two independent state coordinates were omitted:
which native uses are authorized, and whether a prospective acquisition
can still become one. Some observable acquisition/release protocol, a
static retention contract, or other external ownership information must
supply those distinctions. Merely reinterpreting a writer-only generation
cannot create them.

Nor does polynomial multiplication/division solve physical concurrent
updates. This first construction deliberately serializes service, exposes
that cost, and uses the already proved atomic prepared update for the
coefficient/grant transition. A useful later research question is whether
bounded independent reader contributions admit a smaller locally
discoverable representation and a merge rule with preserved exact
multiplicity. Its candidate must keep the silent-reader histories and
the acquisition gap as negative controls.

## 10. Stages and a tiny algebra self-check

| Stage | Present result | Not established |
|---|---|---|
| Mathematical discovery | Exact silent-reader indistinguishability; K-object retention adversary; finite protected-set/multiset information counts | A universal reclamation or synchronization lower bound |
| Algebraic representation | Injective bounded lease multiset via a monic product polynomial; exact root/multiplicity semantics | New polynomial mathematics or a fast concurrent update |
| Conditional theoretical construction | Explicit serial grant/release automaton and prepared atomic coefficient/grant publication; native-use safety invariant | Executed request-slot/guard/reclamation implementation |
| Experimental prototype | Existing scalar hidden-root replacement is a separate prerequisite | No native lifetime protocol or allocator implemented by this note |
| Mature algorithm / engine | Future work | Dynamic handles, unbounded reuse, mutable borrowing, FnOnce/panic/durable recovery and performance |

For a tiny reproducible algebra control, enumerate all multisets of handles
`{1,2,3,4}` with total multiplicity at most two over F5. There are
`1+4+10=15` multisets. Form their padded coefficient triples and require:

1. All 15 triples are distinct.
2. Evaluation at each of the four handle codes is zero exactly when that
   handle occurs in the multiset.
3. Removing one factor corresponds to removing one multiset occurrence;
   a duplicate handle remains a root after one of its two leases ends.

This bounded control checks the arithmetic encoding, not communication,
native references, memory ordering, or a Rust safety proof. No broad
timing/benchmark matrix is needed to establish the information witnesses.

## Fixed provenance

- Parent `lifecycle/CLAIM_LEDGER.md`, LC-A2: active native borrowing and
  destruction are separate semantic obligations; no specific RMW mandated.
- Parent `lifecycle/CROSS_PROOF_REVIEW.md`, transcript lemma and its temporal
  boundary: information indistinguishability requires an explicit observer
  model and is not itself a synchronization primitive lower bound.
- Current `OBSERVABLE_BOUNDARY.md` and `DYNAMIC_INTERFACE.md`: exact scalar
  replacement, hidden non-native coordinate, and retained immutable arena
  scope.
- Current `ANCHOR.md` and `BATCH.md`: coherent packed-word interpretation
  and prepared multi-state publication used only within their stated
  finite SC single-writer contract.
