# Incidence publication with a locally discovered maximal generation

Issue: [#25](https://github.com/nazozero/nazo-state/issues/25). Fixed parent:
`e4743a0748e783bebbd7746edddb78c878ee7ef4`. This derivation uses only the fixed
parent's tree, path-boundary, and cross-proof documents. It does not inspect
the unfinished #19 search or any other live research workspace.

**Status.** A parameterized sequentially consistent finite-word construction
and proof, followed by explicitly conditional extensions. This is not a
proof-kernel formalization, a claim of worldwide novelty, a release/acquire
proof, or an engine performance result. The mathematical ingredients
(incidence, XOR, evaluation of formal linear expressions, monotone sequence
numbers, and repeated collections) have established precedents. The concrete
research contribution here is their representation-level interaction: one
persisted generation simultaneously identifies a logical delta, gives a
local phase-discovery handle, orders the phases, and validates a collected
edge, while the incidence quotient removes phase observations that cannot
affect the answer.

## 1. Model and operations

Fix a finite tree `T=(V,E)` with `n` vertices and maximum degree `Delta`. A
fixed affine vector `a` supplies the fixed total XOR of the labels. Let `B`
be the vertex-edge incidence matrix over `F_2`. Initially one `w`-bit symbol
`c_e` is stored for each edge, and the logical label vector is

```
x = a + B c.
```

Labels are scalar identities; `+` denotes XOR of `w`-bit vectors. In
particular it does not XOR arbitrary Rust values, addresses, ownership or
destructors. The fixed balanced degree-three tree gives at most three
incident symbols per point query and a path of length `L=O(log n)` per swap.
Those are symbol/path bounds, not total concurrent load/store counts.

There is one writer and arbitrarily paused readers. Writer calls are
serialized. A swap of vertices `s,t` computes `delta=x_s+x_t` from the
completed logical state, then prepares the unique path `P(s,t)`. A zero delta
is a no-op. A nonzero swap touches each path edge at most once while
installing a generation. The first construction neither abandons an
installation and restarts under the same generation nor starts a new repair
before publishing the old one. Crashes and Rust panics during installation
are outside this initial contract; Section 10 gives a mathematical abort
extension rather than silently assuming recovery.

All shared accesses in this proof are sequentially consistent atomic word
loads/stores. The finite operation horizon ends before the generation field
wraps. On exhaustion the writer rejects the next modifying operation before
its first shared modification. A read may span arbitrarily many operations
within this horizon; it does not receive a favorable bound on its pause.

## 2. Lift an edge into a phase-dependent symbol

The current edge word is an atomically read tuple

```
W_e = (b_e, d_e, g_e).
```

Here `b_e,d_e` are `w`-bit symbols and `g_e` is a `q`-bit generation. A
separate atomic word `C` is the largest committed generation. Generation zero
is the initial state, with `W_e=(c_e,0,0)` and `C=0`. The word's interpretation
at a coherent physical state is

```
V_C(W_e) = b_e + [g_e <= C] d_e,
X(W,C)  = a + B V_C(W).
```

An implementation can pack the tuple in one `W`-bit atomic when
`2w+q <= W`; `w=16,q=32,W=64` is one finite instance. This is a sufficient
layout, not a proof that all these fields have independent information or
that it is a minimum encoding. Larger labels require another representation
whose atomicity and memory lifetime are separately proved.

The tuple can equivalently be viewed as the formal affine expression
`b_e+d_e z_(g_e)`, evaluated at `z_g=[g<=C]`. Logical decoding and phase
evaluation commute:

```
B eval_C(W) = eval_C(B W).
```

This elementary identity is useful operationally: a reader can cancel a
phase's coefficients locally **before** observing that phase. The generation
is not a pointer to a descriptor. No per-generation record is allocated.
`C` is one paid, shared publication word; it can cause coherence traffic and
does not make the algorithm fully local for writers.

## 3. Full writer state machine

The externally visible state comprises the edge words and `C`. Writer-local
state contains the reserved fresh generation `g=C+1`, endpoints, delta,
traversal frontiers and (for an ordered implementation that chooses to use
one) its path buffer. An edge address is derived from the fixed tree; no
mutable local pointer is needed. There is no active shared descriptor,
descriptor list, pending-node allocation, or retired descriptor pool.
The pending single step consists of a privately constructed **whole next
edge word**, installed by one atomic store. Thus the coefficient, base and
generation are never published separately.

Let `c^old` be the interpreted edge vector when a writer begins. The allowed
transitions are:

| Transition | Precondition | Atomic shared change | Logical effect |
|---|---|---|---|
| Reserve | `C < 2^q-1`, previous writer published | No shared change; privately reserve `g=C+1` | None |
| Install edge `e` | `e` not yet installed for `g` | `W_e := (V_C(W_e), delta, g)` | None, since `g>C` |
| Publish | Every edge of `P` installed | `C := g` | Add `delta B 1_P` |
| Optional clean edge `e` | Current word has generation `g<=C`, nonzero delta | `W_e := (b_e+d_e, 0, g_e)` | None |
| Begin next operation | Previous `Publish` finished | Reserve fresh generation | None |

For a simple swap, all installed deltas are the same nonzero scalar. Cleanup
is optional. If it is used, a cleanup store must first be known to target the
same current word; in the single-writer model it cannot race a second
writer. An implementation must not run an old asynchronous cleanup that
overwrites a later generation. The minimal lazy variant performs no cleanup
stores at all.

### Theorem 1: interpretation survives every split store

Before publishing generation `g`, each already installed edge interprets as
its prior completed value: its new tuple has `g>C`, so its delta contributes
zero. Untouched edges also keep their old interpreted values. This proves
the invariant after every individual install, with no frontier/edge gap.

When all path edges are installed, changing `C` to `g` adds delta on exactly
the path. Incidence cancellation changes precisely the two endpoint labels,
exchanging them. Every cleanup or later lazy absorption substitutes a
symbol by its existing interpreted value before introducing the new
uncommitted delta, hence preserves the current logical vector. Induction
over operations proves that `X(W,C)` is always a legal sequential state.
The publication store is the swap's linearization point.

The proof does not require a particular edge installation order. Ordered and
two-ended schedules affect residual support, path construction and temporary
space, not the validity of these transitions.

### Lazy absorption

Suppose an edge still carries `(b,d,h)` from a committed old operation.
The next writer stores `(b+d,delta,g)` directly on touching it, because
`h<=C<g`. There is no intervening cleanup write and no old record to retire.
Untouched edges retain their old tags. This removes a complete physical
cleanup pass; it does not make completed tags free to read or prove a
performance improvement.

## 4. A generation is also a non-repeating edge identity

For each edge, an install uses a generation strictly greater than every
generation previously installed there. Within a generation there can be at
most one optional cleanup, taking a nonzero `d_e` to zero while retaining
`g_e`. A no-op delta is not installed. Therefore the same complete packed
word can never reappear on that edge before generation exhaustion.

This remains true if an optional cleanup happens immediately before the
next generation: the old generation is retained in the cleaned word. Setting
it back to zero would destroy this argument. Likewise, restarting a partial
repair using a previously used generation is not an allowed transition.

No separate revision is necessary in this scoped state machine. The
non-repetition property, not the mere presence of a timestamp field, is
what proves validation. It is not a claim that finite tags can be reused
indefinitely under arbitrarily paused readers.

## 5. The local maximal-generation theorem

For a vertex `v`, collect its incident edge tuples. Put

```
G    = max(g_e : e incident to v),
beta = a_v + sum_e b_e + sum_(g_e < G) d_e,
rho  = sum_(g_e = G) d_e.
```

The maximum of an empty collection is zero; an isolated one-vertex tree
returns its affine label without consulting `C`.

### Theorem 2: only the local maximum can still be undecided

At any legal coherent physical state, the presence of an edge with
generation `G` means that generation `G` was reserved after all smaller
generations committed. Thus `C >= G-1`. Every observed `h<G` is already
committed, even if its edge was never cleaned. Consequently

```
X_v(W,C) = beta + [G <= C] rho.
```

If `rho=0`, `X_v=beta` is independent of the publication word. The reader
does not need to observe `C`, old generation records, or any global
descriptor set. If `rho!=0`, one observation of `C` suffices, regardless of
how many different older tags remain on adjacent edges.

This is stronger than merely grouping every generation and skipping the
publication load only when **all** coefficients vanish. A later local
generation is a witness that every smaller local generation is already
resolved. Temporal ordering is information present in the representation,
not a hidden read of a global descriptor.

This rule must be applied to a coherent accepted collection. An arbitrary
staggered set of reads need not itself be a physical state. Section 6 supplies
that missing temporal condition.

### An associative summary, including a canceled maximum

Write a collected edge's summary as `(b_e+d_e, g_e, d_e)`. Merge two summaries
by

```
(Q,G,r) * (Q',G',r') = (Q+Q', max(G,G'), R),
R = r    if G>G',
    r'   if G<G',
    r+r' if G=G'.
```

The aggregate is precisely

```
Q   = sum_e (b_e+d_e),
G   = max_e g_e,
rho = sum_(g_e=G) d_e.
```

Associativity and commutativity follow directly from these setwise formulas:
both bracketings of any three disjoint collections sum the same `Q`, select
the same maximum, and sum exactly the coefficients attaining that maximum.
The empty summary is `(0,0,0)` for nonnegative generation IDs. Include the
fixed affine offset in `Q`. The query result is then

```
Q + [C<G] rho.
```

**A canceled maximum is still evidence.** If `rho=0`, keep `G` in the
summary. In particular `(0,G,0)` with `G>0` is not the identity `(0,0,0)`:
merging it with `(Q,h,d)` for `h<G` gives `(Q,G,0)` and proves the older term
already committed. Deleting the canceled maximum and selecting a new
maximum over only nonzero coefficients loses that temporal witness. It may
remain correct if it performs an extra phase observation, but it is not the
same reduced summary and must not be used to justify the saved access.

For example, two incident generation-`7` edges with equal deltas contribute
zero residual but still prove every generation below `7` committed. An
adjacent retained generation-`5` edge can then be folded without observing
`C`. The generation-`7` cancellation must not erase the ordering evidence.

The summary construction also applies to any scalar linear query of
collected edge symbols: multiply base and delta by that query's coefficient
before forming its `Q,rho`, while taking `G` over the **entire actually read
and validated physical footprint**. A read edge with zero algebraic
coefficient can still provide a newer-generation witness. It is not free:
its address discovery, first load and validation load are part of the query.
For several linear outputs, retain one common maximum and a vector of
`Q,rho` values; the same single `C` observation resolves all of them.

### A cleaned maximum is a local commit witness

If a tuple of generation `G` has zero delta because it was cleaned, it could
only have been produced after `C>=G`. Such a tuple proves that every observed
generation is committed. This inference is sound only when zero delta is
never installed for a pending operation, generation zero is handled as the
initial state, and the same coherent-collection validation is used. It is an
additional refinement of the basic MaxGeneration decoder. A Witness decoder
uses it to omit the publication load whenever a cleaned maximum is present.

In particular this refinement is **disabled in the abort extension of
Section 10.1**: that extension can clear a pending generation's delta before
its frontier advances. Main maximal-generation decoding remains valid, but
an abort-cleared word is not a commit witness. Distinguishing the two zero
states or removing the shortcut is necessary before combining the variants.

For associative accumulation, retain one extra Boolean `kappa` recording
whether any word at the retained maximum has zero delta. On unequal maxima
keep the Boolean of the larger maximum; on equal maxima use Boolean OR.
This is associative by the same setwise argument. If `kappa` is true, return
`Q` without observing `C`; if it is false but `rho=0`, also return `Q`.
Otherwise return `Q+[C<G]rho` after the publication load. `kappa` describes a
specific observed zero word; it is not the statement `rho=0`.

## 6. Reader algorithm and proof under arbitrary pauses

One attempt is:

1. Load each incident whole edge word once, into fixed local storage.
2. Compute `G,beta,rho`. If `rho!=0`, load `C` and compute
   `r=beta+[G<=C]rho`; otherwise set `r=beta` without reading `C`.
3. Reload every incident edge word and compare it with the first word.
   Return `r` only if all are equal; otherwise retry.

The Witness variant uses the same collection and validation. If the
collected maximum has a zero-delta word, it instead returns the fully
evaluated `Q` without loading `C`. This variant is restricted to the
no-abort/commit-before-cleanup state machine above.

All first loads precede the optional publication load, and all validation
loads follow it. Validation must compare the entire packed word, not only
the decoded base or label. A failed attempt returns no logical answer.

### Theorem 3: every accepted read is linearizable

An empty footprint (the one-vertex tree) returns the fixed affine value and
linearizes anywhere within its call. The interval argument below assumes a
nonempty footprint.

For an edge `e`, let `l_e` be its first load time and `r_e` its validation
load time. Equal observations imply that no store to this edge happened
between `l_e` and `r_e`, by Section 4's non-repetition property. Hence every
collected edge has its observed tuple throughout the common nonempty
interval

```
I = [max_e l_e, min_e r_e].
```

If the attempt reads `C`, that load lies within `I`. The collected edges and
the observed publication word therefore coexist at that exact instant.
Theorems 1 and 2 show that the computed answer is the legal logical label
then. Linearize the read at the `C` load.

If `rho=0`, the collected vector's interpretation is independent of the
only potentially unresolved local phase throughout `I`. The returned label
equals the logical value at any instant of `I`. Linearize it, for example,
at the end of the first collection. The writer can commit and even touch
unrelated edges during `I`; these do not change this conclusion.

For the Witness shortcut, the zero-delta maximum coexists with all collected
words throughout `I`. Its creation required that generation's commitment,
and `C` cannot decrease. Every observed delta is therefore committed
throughout `I`; `Q` is the correct logical answer anywhere in that interval.

A paused reader may carry old tuples across arbitrarily many completed
repairs. If an observed edge was overwritten, its non-repeating identity
forces validation to fail. If none was overwritten, the common interval and
interpretation still exist. No old allocation is dereferenced and no
announcement is required to retain its scalar copied word. This proves
correctness for long pauses, not a retry or completion bound under an
infinitely active writer.

The proof uses SC order. An implementation using `Relaxed`, `Acquire` or
`Release` needs a separate memory-model proof; successful finite SC traces
do not supply it.

## 7. Why the residual boundary still matters

For a newly installing generation `g`, let `F` be its installed edge set.
Its formal coefficient in the logical decoder is

```
rho^(g) = delta B 1_F = delta partial(F).
```

For ordered installation, `F` is one prefix and the nonzero coefficient
has at most two vertices. For the two-ended walk,
`partial(F)=e_s+e_a+e_t+e_b`, so at most four. These are exactly the fixed
parent's two/four residuals, now derived directly from the atomically
collected edge words; there is no separately advanced frontier certificate
to bind. Once the entire path is installed, the coefficient is supported
only at `s,t`.

At any vertex touched by the currently installing generation, it is the
local maximum. At an internal vertex where both adjacent current path edges
are installed, their deltas cancel and the reader avoids the publication
load even when old tags survive on other incident edges. At a frontier or
endpoint, the pending coefficient remains locally visible.

**Do not confuse two different support statements.** The uncommitted
generation has two/four residual vertices. Under lazy retention, many
vertices can still have a nonzero coefficient from their last completed
local generation and may consult `C`. The global set of gate-reading
vertices can grow with `n`; it is not bounded by four. Eager cleanup can
erase that historical read cost, at the price of extra edge stores.

### 7.1 Settle only the logical boundary

The zero-delta witness yields a sharper alternative to both full cleanup
and completely lazy retention. After publishing a nonzero swap on a path
of length `L`, clean only the path edge incident to each logical endpoint.
If `L=1`, these are the same edge and it is cleaned once. If `L>=2`, there
are exactly two such edges. Leave every other path edge tagged.

**Theorem 4 (boundary settlement).** Starting from the initial clean
representation, if every serialized swap finishes those endpoint cleanups
before the next swap starts, then every point query in every quiescent
state can use the Witness decoder without loading `C`. A swap uses
`L+min(L,2)` edge stores, rather than the `2L` of full cleanup, plus its one
publication store.

Proof: first consider one completed path. Every path vertex observes the
new generation `g`, which dominates every older incident generation. An
endpoint observes its cleaned path edge and therefore has a zero-delta
maximum witness. An internal vertex incident to an endpoint-cleaned edge
also observes such a witness, even if the other incident path edge retains
a nonzero delta. Every remaining internal vertex observes two uncleaned
generation-`g` path edges with equal delta, which cancel. Thus every path
vertex avoids `C`; vertices not on the path have unchanged incident tuples
and preserve whatever gate-free certificate they had before. Induction
from the initial all-zero-delta state proves the statement for arbitrarily
many swaps before exhaustion. The reasoning is the same for ordered and
two-ended installation.

During installation, after publication but before endpoint cleanup, and
between the two endpoint cleanup stores, the main coherent-collection proof
still applies. Any zero witness already present proves the generation
committed. A vertex without one can use cancellation or read `C`. No
atomic paired cleanup is required.

There is also an instantaneous physical-state bound. If every previous
repair was settled before the next began, then during installation the
vertices that would request `C` from a **coherent** local collection are
exactly `supp(delta B1_F)`: touched vertices have fresh maximum `g` and no
zero witness, so only their incidence parity matters; untouched vertices
retain their previous settled certificate. Thus that set has size at most
two for ordered installation or four for the two-ended schedule. Following
publication, cleanup cannot introduce a new gate-demand vertex: every
vertex whose residual changes due to a cleaned edge simultaneously observes
that edge as a commit witness. The set only shrinks to empty.

This is not a bound on all attempted publication loads in a concurrent
execution. A staggered first collection can mix edge generations, compute
a spurious nonzero coefficient, read `C`, and then fail validation.
Rejected-attempt loads and retry counts remain part of measured cost. The
two/four bound concerns coherent physical demand and the interpretation of
accepted snapshots, not the number of threads or addresses that can
speculatively touch the shared word.

The theorem is a concrete write/read tradeoff: at most two extra stores
turn the finite logical boundary into retained local publication evidence
for all vertices of an arbitrarily long path. It does not remove the two
edge collections, writer publication, finite generation horizon, or shared
word packing cost. It also does not allow abort-created zero words to be
treated as commit witnesses.

### 7.2 General linear boundary-cover theorem

Fix any binary linear decoder `x=a+A c`, with fixed physically discovered
row supports. Prepare an edge/cell increment vector `q`, and let
`H=supp(q)` and `r=Aq`. Install one fresh generation on all cells in `H`,
then commit it. Choose a cleanup set `K subseteq H` such that every row with
`r_v != 0` observes at least one cell in `K`. Clean those cells and retain
all other tags.

Then every touched row is gate-free under the Witness decoder. If a row
observes `K`, its zero-delta maximum witnesses commitment. If it does not
observe `K`, none of its generation-`g` coefficients was removed. Its
coefficient remains exactly `r_v`, which must be zero because all nonzero
rows are covered. Untouched rows preserve their old certificate, giving the
same inductive quiescent-state result as Theorem 4.

Conversely, within this specific decoder and cleanup-only family, an
uncovered row with `r_v != 0` has a nonzero maximal coefficient and no
zero-delta maximum. It cannot take either no-gate branch. Thus the condition
is necessary and sufficient **for eliminating the decoder's gate load** in
every row after that operation. It is not an unrestricted lower bound on
all alternative publication representations.

The cleanup problem is a finite covering problem over the actual query
supports. A generic decoder can have a costly cover-selection problem;
its construction must be charged. For a uniform nonempty tree path the
logical support is its two endpoints. One path edge covers both only when
`L=1`; otherwise one incident path edge per endpoint is necessary and
sufficient. This proves the one/two-store optimum within the stated family,
with constant-work selection once the endpoint path edges are known.

This theorem concerns a prepared increment `q`. It does not grant a cheap
construction of arbitrary `q`, a dynamic row directory, or safe simultaneous
overwrites by several writers. Its direct contribution is the precise
relationship between logical residual support and the physical cells that
must become local completion witnesses.

## 8. Charged costs and progress

Let `d(v)<=Delta`, and let a swap path have `L` edges. The direct word layout
uses `n-1` packed edge words plus one publication word. The affine offset,
tree addressing and writer-local parameters are additional explicitly
provided representation data. For the balanced arithmetic tree the
topology is derived from vertex IDs; arbitrary keys still need a separate
locator.

| Item | Lazy minimal construction |
|---|---|
| Successful point-read attempt | `2 d(v)` edge loads; zero or one publication load |
| Reader shared stores / RMW | Zero / zero |
| Reader scratch | `d(v)` copied words plus scalar accumulators |
| Nonzero swap publication | `L` installed edge stores and one `C` store |
| Absorbing retained tags | One old edge load per touched edge; absorbed in its install |
| Endpoint delta discovery | Reads of the two completed endpoint labels; implementation cost counted separately |
| Optional eager cleanup | At most `L` additional edge stores and their input reads |
| Retired descriptor allocations | Zero; no per-generation record exists |
| Retained history | One last-generation tuple per edge, already counted in the edge array |
| Two-ended temporary path state | Constant frontiers and scalar parameters |
| Ordered temporary path state | Whatever the actual path constructor uses; current parent uses `O(log n)` |

Boundary settlement adds exactly `min(L,2)` edge cleanup stores and their
input reads for a nonzero simple-path swap. With the Witness decoder it
guarantees zero publication-word loads on every quiescent point query,
whereas fully lazy retention has no such all-vertex guarantee. Both still
perform `2 d(v)` edge loads per successful attempt. Neither statement is a
measured latency claim.

The writer does not wait for a reader; it has bounded own steps for a fixed
path before finite exhaustion. A reader can retry indefinitely if writes
continually touch its incident edges. Once those edges stop changing, its
next complete attempt succeeds. The construction does not prove a
wait-free read bound, a fairness bound, or a reduction in wall-clock tail
latency. The shared `C` word is a central publication point and must be
included in any later cache/coherence analysis.

## 9. Sharp limits of this representation

### 9.1 A nonzero undecided coefficient needs phase information

Fix an installed edge collection with local maximum `G` and `rho!=0`.
Suppose two legal executions expose the same whole incident words to a
query, one before and one after publication of `G`, and no supplied
information distinguishes them. Their required labels differ by `rho`.
Any deterministic query that reads only those incident words and no
publication-dependent witness obtains the same transcript in both and
cannot be correct for both.

Thus some phase-dependent information is necessary under these exact
premises. The present construction pays one `C` load. This is not a lower
bound requiring that particular global cell, a fence, an RMW, or a read on
every vertex in all representations. An atomically embedded phase, a
locally propagated commit witness, or a valid prior transcript changes the
premises and must be charged separately.

### 9.2 Local residual algebra does not make staggered reads a snapshot

On the three-vertex path, stable edge states `(1,3)` and `(3,1)` both decode
the unchanged middle label `2`. A reader taking the first edge from the old
state and the second from the new state sees `(1,1)`, giving ghost `0` if it
does not obtain a phase-consistent interpretation. Coefficient cancellation
is about a coherent physical state. Whole-word collection and validation
are paid steps that supply that state in this construction.

### 9.3 A threshold represents a prefix, not arbitrary independent commits

With two independently publishable installed repairs, the possible phase
sets are `{}`, `{1}`, `{2}`, and `{1,2}`. A scalar threshold over their ordered
IDs represents only `{}`, `{1}`, and `{1,2}`. More generally `k` independent
binary publication decisions have `2^k` patterns, whereas one prefix of a
fixed ordering has `k+1` patterns. If these patterns require different
logical answers and no other changing memory distinguishes them, the full
publication state must carry at least `k` bits. A word can of course pack
many such bits; this is not a word-access lower bound.

Therefore the prefix mechanism's compression uses the serialized writer
order. Multiple writers could retain a total publication order, or adopt
independent phase information, but cannot claim arbitrary independent
publication merely by reusing the scalar threshold proof.

## 10. Bounded extensions and their exact unproved parts

### 10.1 Abort without reusing a generation

Before publishing `g`, an abort can remove every installed `g` tuple by
storing `(b_e,0,g)` while `C<g`. Each store preserves the old interpretation.
After all `g` deltas have been removed, advance `C` to `g`; with no remaining
coefficient, that publication has no logical effect. The generation is
consumed even though the logical operation is aborted. A stale reader that
mixes the old active tuples with this later `C` must fail validation.

This extends `C` from a committed-operation counter to a resolved-phase
frontier. The edge identity proof still holds because every generation
transitions from nonzero delta to zero at most once. It requires a finite
known installed-edge set and completion of the abort before another
generation begins. It is not a crash-recovery or exception-safety
implementation.

### 10.2 One generation can atomically publish many scalar states

Let a desired completed logical change be `d` with total XOR zero. The
tree-incidence system has a unique edge change `q` satisfying `Bq=d`.
Construct it by subtree XOR, install `(old_e,q_e,g)` on every edge with
nonzero `q_e`, then publish `g` once. Theorems 1–3 apply with edge-specific
nonzero deltas. The result is a finite atomic multi-label assignment whose
precomputed target preserves the fixed total sum.

Alternatively, a batch of paths sharing the same generation has
`q=sum_j delta_j 1_(P_j)`; cancellations can reduce its stored support.
All component paths use one phase, so cancellation between them is legal.
The two/four residual bound for one uniform path does not automatically
extend to an arbitrary batch schedule. Its installed boundary and
construction/merge costs must be measured or bounded separately.

This gives atomic publication of a prepared scalar target. It does not
by itself implement arbitrary transactional read-modify-write, `FnOnce`,
native ownership, conflict detection, or durability. A zero-sum requirement
also belongs to this fixed affine tree; arbitrary changing totals need an
extra encoded root/affine coordinate and a new publication accounting.

### 10.3 A multi-label read has a direct snapshot construction

For a requested finite vertex set `S`, collect the union of its incident
edges once. Let `G` be the maximum generation over that union; materialize
all lower generations. Compute each requested vertex's coefficient at
`G`. If any is nonzero, sample `C` once, then validate the union of edges.
The same common-interval proof yields the entire requested vector at one
instant. The cost is twice the number of distinct collected edges plus at
most one publication load. Several separate point-read calls do not form
this snapshot automatically.

### 10.4 Independent phases: algebraic superposition is valid, installation is separate

For formal independent phase bits `z_1,...,z_k`, an edge can hold
`b_e+sum_j d_(e,j) z_j`. At a vertex, combine coefficients first:
`rho_(v,j)=sum_(e incident to v) d_(e,j)`. Only nonzero coefficients can
affect that query. This is valid for overlapping paths and arbitrary
independent phase assignments, including partial installation.

A conditional physical construction exists if each edge's whole formal
record is atomically readable with a non-repeating identity, all phase
cells have stable identities, installation preserves already present
terms, and each operation publishes only after installing all its terms.
A reader can collect edges, collect needed phases twice, then validate the
edges. If the phase identities/values are non-repeating (a fresh phase bit
only changes `0->1`) and the two phase collections agree, their common
interval lies inside the unchanged-edge interval. This produces a coherent
point value. It costs the actual term storage and phase accesses; it is not
the single-word one-tag prototype.

The missing engineering/theoretical issue is simultaneous installation on
one edge: independent writes that replace a record can lose each other's
terms. Per-writer sheets, an atomic merge, or another representation would
need a full construction and cost proof. Algebraic commutativity alone does
not grant an atomic merge or a local allocator.

Even edge-disjoint paths do not make arbitrary swaps independent. With
labels `(1,2,4)` on a center and two leaves, two writers can compute deltas
`1+2=3` and `1+4=5` from the same initial center. Independently committing
both adds them to produce center `7` and leaves `(1,1)`, which is not any
sequential composition of those swaps. Prepared additive updates commute;
state-dependent swaps need a separately proved dependency rule.

### 10.5 Dynamic topology, values, and persistence remain separate gates

Changing tree incidence `B` changes both address discovery and decoding;
the fixed-row proof does not authorize a reader to use mismatched old/new
topology. A phase-dependent topology would introduce products of topology
and edge selectors, so even a proposed linear lift must account for those
cross terms and discoverability. This is a concrete next mathematical
problem, not an automatic extension.

Scalar generation identity is also not a proof that a borrowed native
object remains alive. The present construction retains scalar copies in
reader-local variables, and it never follows or frees a historical object
pointer. Replacing a scalar with a handle requires a stable object/lifetime
construction; exact TTL does not provide that construction.

Finally, a durable publication could stage and synchronize the prepared
edge changes before making a corresponding durable commit decision, but
the SC memory proof says nothing about torn persistent words, crash
ordering, recovery or synchronization completion. No WAL property is
claimed here.

## 11. Falsifiable next questions

1. Can local commit witnesses preserve the no-cleanup writer cost while
   eliminating historical endpoint reads of `C`, without adding a new
   reader-visible split-state gap? Count the witness representation and
   writes; retain the two before/after-publication worlds as a negative
   control.
2. Can bounded multiwriter overlapping terms be merged using a new compact
   representation whose update preservation and phase-discovery costs are
   proved? Begin with two writers and a three-edge tree, not an implicit
   unbounded descriptor bag.
3. For a zero-sum multi-label target, what installation schedule minimizes
   the maximum nonzero boundary with exact weighted edge deltas? A valid
   schedule and a counterexample to a claimed bound are both useful.
4. Which exact additional information permits topology changes or native
   value reuse while keeping a reader's coherent-generation certificate
   valid? The scalar no-reclamation result should be preserved as a control,
   not silently generalized.

## Fixed mathematical provenance

- Parent `encoding/EXCHANGE_TREES.md`: incidence decoder, path repair,
  degree-three and logarithmic path bounds.
- Parent `lifecycle/PATH_BOUNDARY_CERTIFICATES.md`: three-vertex ghost,
  ordered two-point boundary, metadata-first/edge-first failures.
- Parent `lifecycle/CROSS_PROOF_REVIEW.md`: actual two-ended order,
  five-vertex tight four-residual example, distinction between static
  information bounds and concurrent synchronization obligations.
- Parent `CONNECTIONS.md` and `REPORT.zh_CN.md`: cross-track attribution,
  separate mathematical/constructive/prototype/engine stages.

The proofs in this file are deductions from the stated finite model.
Independent executable checking and external prior-art review are separate
artifacts; neither is implied merely by this document's existence.
