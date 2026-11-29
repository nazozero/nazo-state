# Stable meaning, sealed history, and durable certificate cuts

Parent checkpoint: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Status: model-specific propositions with elementary proofs. Independent finite
checks are separate from the proofs. This document makes no worldwide novelty
claim and no Rust memory-model or full-engine performance claim.

## 1. Semantic model and costs

Let H be a finite retired event poset. Event identity is stable and never reused.
A certificate denotes a downward-closed set, not a physical stream number. The
allowed historical questions are membership of an exact event x in the ideal
denoted by a certificate. Exact identity, effect bytes, and proof metadata are
separate resources. Identifying two events in a query quotient never identifies
their native keys, payloads, or recovery effects.

Let R be a finite set of historical *portals*. A portal r has fixed meaning
D(r)={x in H:x<=r}. A portal certificate S subset R denotes D(S)=union D(r).
Arbitrary subsets S may be supplied. The set R need not be an antichain. This
model is useful only when all retained old certificates are expressible this
way and all future edges into H are required to factor through these portals.
Neither condition follows merely because a frontier has bounded width.

## 2. Exact query quotient and its online closure

Define sigma_R(x)={r in R:x<=r}.

**Proposition C1 (exact minimal portal quotient).** For all x and S,

    x in D(S) iff sigma_R(x) intersect S is nonempty.

Two historical events give identical answers for every portal certificate if
and only if their signatures agree. Consequently every deterministic exact
query representation must distinguish each distinct signature class, although
its physical encoding need not store one bit vector per event.

*Proof.* Expand the union in D(S). Equal signatures imply equal intersections.
For unequal signatures, choose a portal in their symmetric difference and use
the singleton certificate containing it. This is a discrimination theorem about
query classes, not a lower bound in words, cache misses, or per-event bytes. QED.

Now extend the graph upward with active events. Each new event names earlier
active predecessors and a finite set of portals; it may not point to any other
historical event. Define T(v) as the union of the directly named portals and all
T(p) of active predecessors. Then

    x<=v iff sigma_R(x) intersect T(v) is nonempty   (x in H).

**Proposition C2 (sealed-extension closure).** The above equality is invariant
under every allowed insertion. A union certificate of active events uses the
union of their T sets. Reassociation and union composition are exact.

*Proof.* Every path from H to an active event enters the active subgraph through
one of the named portals. Induct on arrival order. Every such path is counted;
every counted portal supplies a path. An old signature is never rewritten. QED.

Charges: materializing T(v) can cost O(|R|/word_bits) words or the sparse union
cost; deciding true predecessor edges is not free. With arbitrary active
fan-in, union costs remain. Immutable sharing can avoid duplicate physical
storage but needs a traversal/index and reclamation proof. C2 does not solve
online transaction conflict discovery.

## 3. Chain-run compression, and what it is actually compressing

Let C=(x_1<...<x_l) be one fixed historical chain. For i<j,

    sigma_R(x_j) subset sigma_R(x_i).

**Proposition C3 (chain-run bound).** Signatures along C form at most |R|+1
constant runs. For a partition of H into k fixed chains the number of runs is
at most k(|R|+1), and also at most |H|. The number of nonempty changes on a chain
is at most |R|, because a portal disappears at most once as the rank increases.

An exact scheme stores immutable chain/rank handles for events and each run's
last rank and signature. A historical query binary-searches the run endpoints
and tests intersection with S. Endpoint count depends on interface size rather
than chain length, but explicit dense signatures give O(k|R|^2) bits plus
O(k|R| log |H|) endpoint bits. Alternatively each portal stores one cut rank per
chain, giving O(k|R| log |H|) bits and query cost O(|S|) comparisons. These are
standard monotone chain-cut / reachability-label ingredients; the proof does
not declare them a new vector-clock algorithm.

Immutable chain/rank labels must be created and preserved. If event IDs are
arbitrary opaque handles, their handle-to-chain/rank mapping is O(|H|) in the
simple implementation and cannot be omitted from accounting. Physical payload
storage and arbitrary old transaction replay remain additional. A chosen
historical partition can freeze even while active components change, provided
old certificates never reinterpret its handles using current stream slots.

## 4. Exact obstacles to deleting portal meaning

**Proposition C4 (positive portal necessity).** Let C be a historical ideal.
If C=union_{r in S} D(r) for S subset R, every maximal element of C belongs to R.
Conversely, adding all maximal elements of C to R makes C representable.
Therefore the unique smallest portal set capable of representing a family F
of old ideals by positive unions is union_{C in F} Max(C).

*Proof.* If x is maximal in C and x<=r for a selected r, then r is also in C,
so maximality forces r=x. Conversely every element of a finite ideal lies below
one of its maximal elements. QED.

In particular, retaining all principal-ideal certificates requires R=H. Width
two does not prevent arbitrarily many distinct old cuts on one chain. Positive
portal deletion therefore cannot eliminate arbitrary historical exact queries;
interval encodings or immutable expression cuts are distinct representations
and must be charged in their own model.

**Proposition C5 (unrestricted attachments prohibit merging).** Suppose future
up-growing insertions may attach above any chosen historical event and future
membership queries must be exact. No two distinct historical events can remain
permanently equivalent for all allowed continuations.

*Proof.* For x!=y, antisymmetry implies x is not <=y or y is not <=x. Suppose
x is not <=y. Add a new maximal event z whose historical predecessor ideal is
D(y). Then y<=z and x is not <=z. The case y is not <=x is symmetric. QED.

This does not prove O(n) metadata is necessary under every encoding. A total
chain has distinct ranks in O(log n) bits per handle and regular structure.
It proves only that a quotient merging events' future meanings is invalid
without a restricted attachment interface or an escape path retaining the
necessary distinctions. A new attachment to an omitted history point can be
an explicit unseal/rebuild operation, with its work and durable transition
charged; it is not a free extension of C2.

## 5. Stable certificates for a changing chain representation

A mutable stream slot is not an event identity. If an old certificate stores
only (slot, ordinal) while events may move between slots, changing the slot's
sequence changes that certificate's meaning. The inherited width-two example
makes the issue concrete: old streams [a,c] and [b] become [a] and [b,c]. The
old complete-ideal cuts (2,1) now either fail validation or lose c if ordinals
are clipped. Neither behavior preserves the previously issued certificate.

A precise positive control gives each certificate immutable sequence-expression
roots, with immutable cut handles inside those expressions. New versions can
share leaves or subexpressions, but never overwrite a node on which an old
certificate depends. The certificate's denoted event set is the union of its
root interpretations. Its meaning is independent of later mutable slot names.

This is persistent representation, not a claim of constant total history.
Charges include new expression nodes, reference metadata, old root pins,
lookup/traversal cost, retained effect bytes, and durable dependencies. If a
balanced persistent sequence supports an update by p copied nodes, its p nodes
must be logged or recoverable before any new root is exposed. Merely changing
one mutable root word does not make that persistence work disappear.

## 6. Durable cut model and publication theorem

Each immutable record has a stable unique ID, a kind, complete body, and a
finite dependency list of earlier IDs. The record graph is acyclic. Records
include event effects, expression nodes, certificates, and checkpoint seals.
A record may be volatile, durable-complete, or torn. A durable root is
*recoverable* exactly when every reachable dependency is durable-complete,
unless a durable checkpoint record explicitly supplies the same interpretation
and effects through a separately verified materialization.

The abstract observer may see a certificate only at a publication step.
A recovery operation admits only recoverable root records and reconstructs
their complete atomic effects as one logical transaction. Uncommitted staging
records are not observable effects. This is an abstract failure model; no claim
is made that a particular filesystem produces atomic arbitrary-size records.
An implementation must supply framing/checksums/atomic decision semantics.

**Proposition C6 (sync-before-publication invariant).** If each publication of
root c is enabled only after the complete transitive dependency closure of c
is durable (or replaced by an interpretation-equivalent durable checkpoint),
every observed certificate remains recoverable after a crash at any subsequent
step, provided referenced durable records are not destructively reclaimed before
a durable replacement exists.

*Proof.* At publication, the root and every required dependency are durable.
Further staging and durable appends cannot remove them. A permitted retirement
replaces the entire required interpretation and effects with a complete durable
checkpoint before deletion. Induct on steps. A crash discards only volatile or
torn records, so the observable root's recoverable interpretation survives. QED.

The theorem's guard is a closure obligation, not a mandatory global scan.
Dependencies already proved durable may be named by durable handles. Checking
only the freshly written dependency boundary suffices if handles' established
meaning remains immutable and retained. Thus stable identities allow dependency
locality; proving that durability handles really have that established meaning
is part of the implementation contract.

**Proposition C7 (independent extensions commute).** Two append batches whose
new IDs are disjoint, whose dependency edges point only to a common durable base
or within their respective batch, and whose logical effects commute, can be
synced and published in either order. Their record union is acyclic, each root
closure is unchanged by the other batch, and recovered effects agree.

The proof is direct disjoint union plus the effect commutation premise. No
whole-store frontier is necessary in this model. Disjoint record IDs alone do
not imply independent effects: conflicting writes or undiscovered transaction
edges invalidate the premise. If one batch names the other, the real dependency
imposes the corresponding stable-before-publication order.

## 7. Negative controls and limits

- A synced root with an unsynced child is not recoverable. Separate log streams
  do not inherit one another's flush completion.
- A complete record with an omitted true dependency is unsound even when every
  recorded edge is durable. Graph discovery and certificate checking differ.
- Publishing first and syncing later leaves an unrecoverable crash window.
- Reclaiming an old node before its replacement checkpoint is durable invalidates
  an already observed certificate.
- Reusing a stable ID for a different body changes old certificate meaning even
  when both versions are individually durable. IDs must be nonreused or carry an
  incarnation whose decoding metadata remains available.
- A durable numerical frontier does not recover missing native effect bytes.
- C6 is not linearizability/opacity for concurrent transaction construction, and
  does not prove Rust aliasing safety, borrower quiescence, TTL correctness, or
  bounded reclamation in the presence of indefinitely held certificates.

## 8. Relation to existing work

The parent proves ideal and width facts and records the online/offline gap.
Dilworth chain decomposition, antichain frontiers, vector clocks, chain-cut
reachability labels, persistent data structures, and dependency-ordered logging
are prior techniques. Taurus explicitly encodes dependencies as LSN vectors and
compresses them; it is a necessary control, not something this document can
claim to have invented. The contribution here is the explicit combined model,
query-relative retirement conditions, minimal positive portal obligation, and
checked stable-meaning/durability escape paths for the new online assignment
research. A new asymptotic construction or demonstrated engine gain remains
unestablished.

## 9. Specialization to the width-two immutable sequence construction

The parallel `math/` investigation proves an ordinal-prefix property of
incomparability components in up-growing width-two posets. Its construction
uses immutable `Run(lo,hi)` nodes (exact half-open arrival-ID intervals) and
`Concat(left,right)` nodes; concatenated event sets are disjoint and every left
ID precedes every right ID. Empty expressions need no record. A live state has
two expression roots whose interpretations partition all arrived events into
two valid chains. The event handle is its nonreused arrival ID. Unlike arbitrary
opaque IDs, this model needs no hidden per-event handle-to-rank map.

**Proposition C8 (immutable cut inheritance).** For roots q_0,q_1 and cuts
c_0,c_1, define

    I(q,c) = union_{i=0,1} {x in Eval(q_i) : x <=arrival c_i}.

Use an explicit empty-cut sentinel. Every ideal of the represented poset has
such a certificate, because its intersection with each chain is a prefix.
Every issued certificate preserves its exact meaning through every later
construction step that only allocates immutable nodes and changes live roots.

*Proof.* Along each represented chain the arrival order agrees with its poset
order. A finite ideal's chain intersection is therefore exactly the events up
to its last included arrival ID. `Run` and `Concat` have immutable denotations;
an induction on their DAG proves Eval of each old root never changes. Changing
live roots cannot change the fixed roots in an issued certificate. QED.

A certificate supplied externally still needs an ideal-validity check unless it
is constructed by a protocol already ensuring closure; arbitrary independent
cuts may violate cross-chain dependencies. For example a<c and b<c forbids a
certificate including c but omitting b. C8 is representation completeness and
stable interpretation, not free validation of any two cut words.

If the online construction allocates at most b nodes per arrival and each new
node has at most two children, then syncing those new node bodies and the new
certificate suffices when all child handles already denote durable immutable
records. At most O(b) new dependency edges and record bodies are introduced.
No traversal of already-established durable closure is logically required for
this *incremental proof*. An implementation may use a durable-handle type or
retained durability bit justified by prior successful synchronization; its
publication/reclamation synchronization is still charged.

The node bound does not imply bounded lookup depth, reclaim latency, historical
space under indefinitely held certificates, or event-wise bounded reassignment.
The math construction currently has O(n) worst-case expression height; a simple
membership traversal can therefore take O(n). Its constant number of structural
changes is a representation escape from event-color recourse, not a proof that
only constant many old events change conceptual chain color.

This specialized use of ID intervals preserves every event exactly, unlike C1's
query quotient. The portal lower bounds in sections 2–4 do not prohibit it:
they concern merging future meanings or using only positive portal unions,
whereas expression cuts keep distinguishing arrival identities and arbitrary
old chain cuts.

## 10. The permanently frozen prefix as an exact virtual base

Let P=B ⊕ A be an ordinal sum: every event of B precedes every event of A.
Assume allowed future arrivals extend A upward and remain above every event of
B. The width-two component-freeze lemma supplies this premise for a permanently
frozen component prefix. It is a structural premise, not an arbitrary decision
to force an order on otherwise independent events.

**Proposition C9 (exact frozen-base factorization).** The ideal family is

    J(P) = {I in J(B): I != B} disjoint_union {B union K: K in J(A)}.

Every certificate touching A includes all of B. Every future principal-ideal
certificate includes all of B. After a seal beta with fixed denotation B is
established, such certificates can use (beta, K); a query about x in B returns
true, and a query about x in A is delegated to K. New dependency proofs need
one boundary handle for B and do not need to repeat all B's dependencies.

*Proof.* If I contains a in A, downward closure and b<a for every b in B force
B subset I. Its intersection with A is an ideal of A. If I is contained in B,
it is an ideal of B, with the full B represented by K empty. Conversely each
listed set is downward closed. The future assertion follows from the stated
ordinal-sum extension premise. QED.

The count identity |J(P)|=|J(B)|+|J(A)|-1 follows, illustrating exactly which
historical distinctions remain relevant. Historical certificates for proper
ideals of B do not become the full base: they retain their original immutable
roots/cuts or an exact alternative decoder. Future operations that explicitly
ask about an interior historical cut also use that historical interface. The
new base shortcut must not silently answer those questions as if every event
were included. C9 therefore coexists with C4's necessity result: beta is a
virtual seal with the full ideal B as meaning, not a portal r in H whose only
meaning is one principal ideal, and proper-B certificates are not deleted.

To make beta a *durable* handle, persist the complete recoverable native effects
or an exactly equivalent materialized state, the declared dependency closure,
the seal's immutable meaning, and any interpreter data needed by retained old
certificates before publishing beta or reclaiming replaced records. A current
state snapshot alone does not automatically preserve old transaction replay or
all historical queries. Capturing/sealing B may require O(|B|) work, exact effect
bytes, and borrower/certificate quiescence; alternatively it can aggregate
previously proven durable pieces with charged incremental work. C9 removes
repeated *future dependency-proof* maintenance, not those initial obligations.

The structural equality depends on true precedence, not merely event arrival
order. If b and a are independent, replacing b by a mandatory base prerequisite
changes the reachable ideal family; a one-event-per-side antichain is the
smallest negative control. If B contains an unflushed effect, the order theorem
does not make that effect durable. If a retained old certificate denotes a
proper subset of B, replacing it by beta changes its meaning. These are three
separate rejected shortcuts.
