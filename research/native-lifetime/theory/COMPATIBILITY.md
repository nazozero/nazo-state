# Publication, physical representations, and native lifetime

Issue #33, fifth-round continuation. This note is a mathematical compatibility
review, not an implementation or performance receipt. All propositions below
are scoped to their stated model; none is a new universal reclamation lower
bound. Originality is limited by the primary sources in
[`../sources/PRIOR_ART.md`](../sources/PRIOR_ART.md).

## Frozen inputs

- #33: `f0c662d9da699985c03b158c7d0ae39c21e8d9f7`, especially
  `theory/NATIVE_LIFETIME.md`, `theory/DURABILITY.md`, and the final report.
- Q/#34: `1778a60935b851e463d02cc05b3a7b50d20b8fd3`, especially
  `theory/REGION_CERTIFICATES.md`, `theory/ADDRESS_STABILITY.md`, and
  `prototype/src/certificate_cell.rs`.
- Q's frozen mathematical inputs remain #26
  `9ab062fb5cf074a67ec35a49772ce7c636f48e9d` and #28
  `16a49082ccec43d00c354bae1e640487ecfb5a52`; this review does not modify them.

Q's local certificate cell preserves complete identities, keeps Box pointees
stationary, and admits bounded descriptor moves under exclusive access. A
certificate flip can swap the first two complete descriptors. Its global
continuation invariant is a path-accounting invariant, not a local bit alone:
the certificate of region i equals `[P_i > 0]`, where P_i counts resident
descriptors whose home-to-destination path crosses i. Q explicitly leaves
native concurrent publication and reclamation open.

## 1. The unit of protection is the query's interpretation closure

For a published representation R and query q, let C(R,q) contain every memory
location whose value is required to interpret the query. This includes:

1. Routing geometry, capacity, and layout identity.
2. Every examined regional certificate, complete descriptor, occupancy field,
   and exact-key collision fibre.
3. The native object eventually borrowed, if the query succeeds.

The closure is query-dependent. A negative query has no returned payload but
still depends on an exclusion certificate and the routing geometry in which
that certificate is valid. It can require more regions than a successful hit.

**Proposition 1 (conditional composition).** Suppose a reader obtains R with
a sound acquisition protocol before accessing C(R,q). Suppose all ordinary
bytes in that closure remain immutable, their allocations remain live until
the guard ends, and the sequential query is correct for R. Then executing the
query under that guard is memory-safe and returns the result for R. If R was
the current root at some point during acquisition, that point supplies a
linearization point for this snapshot query.

Proof: the acquisition protocol supplies the lifetime and initialization
ordering for the root. The closure invariant extends these obligations to
each subsequent access. Immutability makes the execution equal to a
sequential execution on R, to which the sequential proof applies. This
proposition assumes a sound root-to-closure lifetime relation; a hazard on the
root allocation alone does not establish that relation automatically.

The useful research consequence is concrete: one paid grant can cover layout,
exact lookup, a negative certificate, and native borrowing when all four refer
to one immutable interpretation closure. Paying separately for a registry
lock, scalar seal, and Arc acquisition is not mathematically required by this
restricted representation. Whether a cheaper closure can be maintained is
the unresolved construction problem. Immutable roots, RCU, and hazard
protection themselves are established techniques.

### Counterexample C1: a stable native address does not preserve its identity

Start with descriptors `[(a, ptr_A), (b, ptr_B)]`. A certificate flip has the
correct endpoint `[(b, ptr_B), (a, ptr_A)]`. If a writer swaps the word fields
before the owner fields, an intermediate image is
`[(b, ptr_A), (a, ptr_B)]`. A racing query for b returns A. All pointees can
remain alive and stationary throughout. Even making each individual field
atomic does not restore the missing word-owner association. Ordinary racing
Rust field accesses would additionally be a data race. Post-read validation
cannot repair such undefined behavior.

### Counterexample C2: an old route cannot interpret a new certificate

A reader obtains an old directory routing key k to region A. A split places k
in B and removes k from A before changing the directory. A reader resumed on
the old directory can report absence from A. Keeping A's allocation alive
does not fix this logical error. Either the old A remains an intact snapshot,
or the protocol needs an explicitly validated forwarding/transition rule.

Thus Q's endpoint move bound and P's lifetime bound cannot simply be added.
The intermediate representation must itself have a defined decoder, or must
remain private until one coherent root/descriptor becomes visible.

## 2. Root protection and shared native ownership

An immutable metadata version may contain Copy pointers while one independent
owner holds each non-Clone T. This permits metadata rebuilding without cloning
payloads. It does not permit duplicating a `Box<T>` owner by copying its bits.

Let V be the live or potentially acquirable immutable versions and let
M(v,o) be 1 when a guard on v may access native object o. A necessary
reclamation condition is

\[
\forall v\in V,\quad M(v,o)=0.
\]

This is an incidence condition, not a prescription to implement a full
matrix. Reference counts, tracing, epochs, hazards, or a new representation
can maintain conservative evidence for it. The acquisition gap must also be
covered; merely sampling the currently announced versions is insufficient
without an ordering proof.

### Counterexample C3: the most recently retired root is insufficient

Versions are `R0={x}`, `R1={x,y}`, `R2={y}`. A guard retains R0. No guard
retains R1. Retiring R1 and freeing every object removed by its successor
would free x even though the guard on R0 still accesses x. Protecting R1 is
irrelevant to this earlier surviving incidence. Whole-root reclamation is
sufficient for disjoint, fully replaced owning batches; structural sharing
requires an additional ownership rule.

**Proposition 2 (connected-incidence reduction).** In a linearly ordered
version history, assume each exact object identity is inserted once, removed
once, and never resurrected. Then the versions containing it form an interval
`[birth, death)`. For a protected-version set H, the incidence condition for
a removed object is exactly `H ∩ [birth, death) = ∅`, once the acquisition gap
is separately excluded.

Proof: an identity's membership changes only from absent to present at birth
and from present to absent at death. Membership is constant between those
events. Intersection therefore exactly describes a retained version that
can access it. This is a specialization of the lifetime-interval idea already
used by Hazard Eras and IBR, not an originality claim. Branching versions,
resurrection, mutable child pointers, or root-borrow transfer invalidate the
simple interval representation unless their extra incidences are included.

### Ownership return is stronger than removal

A successful removal can make an object absent from new snapshots while old
guards retain `&T`. Returning unrestricted owned T immediately would allow the
caller to move, mutate, or drop it while those references remain valid. A
correct API must wait for the relevant guards, return a delayed ownership
token, or return some shared ownership form. Any comparison must state which
contract it implements. This semantic cost cannot be hidden by changing a
`remove -> T` requirement into `remove -> bool` during measurement.

Arbitrary Drop implementations are user code. Exact destruction and ownership
transfer must be outside publication critical sections or explicitly carry a
postcommit-panic contract. Custom destructors and unboxing also distinguish
this task from the published CDPT API; its restrictions cannot be silently
imported as equivalent native-value semantics.

## 3. Multiple roots and transactions

For two independently published groups, initial state `(A0,B0)` and a logical
transaction targeting `(A1,B1)`, publishing A then B admits `(A1,B0)`. Sound
per-group guards only establish lifetime; they do not reject that mixed view.
Required alternatives include a common publication root, a descriptor that
interprets both states, or validation of the complete read union under a
proved ordering. This is where the parent Local Seal coverage requirement
must reappear: every affected query needs a witness for the same commit.

A single immutable root CAS permits concurrent preparation and removes a
writer mutex, but the root's modification order still orders successful
publications. It also creates conflicts between disjoint updates if both
replace the same root. That is a measured design cost, not a proof that all
multiwriter algorithms require this particular global bottleneck.

An exactly-once FnOnce closure cannot generally be retried against a new
snapshot after a failed CAS. Permissible contracts include conditional
publication returning the staged owned proposal unchanged on failure, or a
pure/replayable operation with an explicit retry contract. Re-executing a
user closure with external effects is a semantic change.

The parent Release-prefix proof depends on one common serial installation
order and no packed-word ABA. Independent Release writes by conflicting
writers do not establish that common order. A native pointer publication
protocol requires its own proof; the scalar prefix theorem cannot substitute
for ownership transfer or concurrent writer admission.

## 4. Synchronous persistence needs a durable decision edge

The parent's serial protocol stages all fallible work, appends a complete
logical intent, requires successful sync, then creates the finish-on-Drop
repair. This avoids its preserved failed-sync/Drop publication bug.

### Counterexample C4: synchronized losing proposals are not commits

Both A and B read root R0 and prepare distinct conditional successors RA/RB.
Their complete intents both reach stable storage. A's CAS succeeds and is
acknowledged. B's CAS fails and reports a definitive conflict. The process
crashes before any durable record distinguishes those decisions. Replaying
the last complete intent RB would lose acknowledged RA and apply an operation
that returned failure. Swapping the winners yields the same prepared-log
contents but requires a different recovered state. A recovery procedure that
observes only those contents cannot be correct in both histories.

This is an indistinguishability proof for this particular proposed log
protocol. It does not rule out a persistent root CAS, a persisted choice
record, preassigned serial commit order, helping, or a different explicit
uncertain-result contract. Merely adding a parent identity to every intent
does not identify which competing child won.

For a minimal positive single-publisher experiment:

| Boundary | Reader-visible representation | Required recovery information |
|---|---|---|
| Private allocation / layout planning | old | old committed identity |
| Native serialization / full-key encoding | old | no visible new references |
| Append but no successful sync | old | uncertain complete intent allowed |
| Sync succeeds, before publication | old | complete successor recoverable |
| Atomic publication completes | new | same recoverable successor |
| Old guards drain / native destruction | new | no dependency on old heap addresses |

Heap addresses are not restart identities. All referenced native values and
the logical association of full keys must be recoverable before a durable
publication can be acknowledged. A transaction's durable decision and its
volatile lifetime cut can share a logical identity, but their physical
completion events differ. Reclaiming old volatile objects cannot stand in
for synchronizing a durable decision.

## 5. Minimal next compatibility experiment

Use two small immutable regions and one protected publication descriptor.
Include arbitrary non-Clone values with nested owned storage and a destructor
counter. Perform insert, replacement, removal, certificate flips, split/merge,
and a two-region atomic update. The first implementation may copy the bounded
metadata; charge those copies and allocations. Preserve C1–C4 as negative
models rather than executing undefined Rust code.

Pause readers (a) before grant validation, (b) after grant but before first
access, (c) while holding an old layout across split/merge, and (d) after
following a shared survivor. Check exact keys, negative queries, stable native
addresses, complete transactions, and final destruction counts. Native writes
must include allocation, staging, publication, retirement, and eventual
destruction in their measured contract. Stop at an honest small construction
if the general maintenance rule is not proved.

Full-path physical cost is a vector rather than a single move count:

\[
(\text{reader grant writes},\ \text{dependent lines},\
 \text{metadata copies},\ \text{writer contention},\
 \text{retirement scans},\ \text{retained bytes},\
 \text{serialization and sync}).
\]

The next mathematical objective is to find a smaller maintained interpretation
closure and a cheaper proof of its native incidence, while retaining exact
negative queries and atomic moves. It is not enough to optimize the root
load and leave these remaining stages uncharged.
