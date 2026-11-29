# Exact and conservative certificate repair across one observation cut

Status: derived during the C4 implementation; submitted for independent
review. This document does not claim a new general abstraction theorem or an
executed additional storage layout. C1–C4 source and hardware checkpoints are
separate evidence. In particular, the empty-support refinements and the tile
in Section 8 are **unimplemented** in the C4 source used for measurement.

## 1. Declared model: native state survives, auxiliary choices may change

Let `X` be the authoritative state domain. It includes every exact key,
native value, deadline and logical identity required by the admitted engine
contract. Fix one operation `a` and its valid predecessor domain. Assume the
native transition `T_a` is already well defined and implemented with the
required exclusion, lifetime, atomicity and durable-decision rules. This
assumption does not make its work free.

Let `Q` be a finite set of auxiliary certificate values. For each `x in X`,
let `C(x) subseteq Q` contain the legal certificates for that exact state.
The complete representation is `(x,c)` with `c in C(x)`. The certificate need
not determine `x`, nor every future observation of `x`. A one-sided gate is a
typical example: it can sometimes exclude work and otherwise consult `x`.

Fix the complete observation `h_a(x,c)` available to the certificate-repair
step. For a fixed operation and bounded machine representation its possible
observations form a finite set `O`. Observations include all information that
can affect the choice: already read native fields, old summaries, occupancy,
request arguments and admitted protection facts. Fields retained or moved
blindly are still physically charged even if their values are not inspected
to select the repair.

For a reachable observation `o`, define

```
F_a(o) = { (x,c) : (x,c) is an admitted predecessor and h_a(x,c)=o }.
```

The repair must select one new certificate `g_a(o)`. No omitted global
history, undisclosed retry or unpaid per-state table is available. The
authoritative state is updated by `T_a`; this question is only which
auxiliary certificate can be installed using the declared observation.

## 2. Necessary and sufficient finite repair criterion

**Theorem.** A sound certificate selector exists exactly when, for every
reachable `o`,

```
I_a(o) = intersection { C(T_a(x)) : (x,c) in F_a(o) }
```

is nonempty.

**Necessity.** Indistinguishable predecessors produce the same `g_a(o)`.
Correctness requires this value to belong to the successor's legal family
for every such predecessor. It therefore belongs to their intersection.

**Sufficiency.** Order the finite set `Q` once. For each reachable `o`, select
the first member of the nonempty intersection `I_a(o)`. Installing it is
legal for every predecessor that can produce `o`. QED.

This proves existence, not a cheap implementation. A selector table can be
exponential in the observation width. Computing an intersection from an
implicit state family can itself be intractable. Predicate evaluation,
selection, table storage, decoding, writes and the native transition remain
paid work. Adding a read refines `F_a(o)` and can enlarge the intersection;
choosing the cheapest sufficient reads is a separate optimization problem.
The criterion does not promise an efficient general optimizer.

### Commands instead of replacement metadata

For physical rearrangement, raw successor arrays for different native states
should **not** be intersected: their untouched keys and values differ. Use a
common finite repair-command domain `M` instead. For each concrete predecessor
representation `r`, let `Good_a(r)` contain commands that preserve the native
ownership contract and reach a legal representation of its logical successor.
Then the identical proof gives

```
intersection { Good_a(r) : h_a(r)=o } != empty.
```

A command can specify slot transfers, a permutation or a bounded metadata
rewrite. Its physical reads, writes and dependent loads are charged even when
it transfers fields without using their contents as branch information. A
bounded-recourse question restricts `Good_a(r)` to commands within the stated
budget. A nonempty endpoint family alone does not prove an online repair
algorithm within that budget. This distinction separates the finite endpoint
oracle from the constructive C1–C3 controllers.

## 3. Exact specialization: I's future-summary obligation remains

I is fixed here at
`5ea541e1f539a662b3a74b5e3faacbdf90167472`,
[`TRANSITIONS.md`](https://github.com/nazozero/nazo-state/blob/5ea541e1f539a662b3a74b5e3faacbdf90167472/research/issue24-round5/theory/TRANSITIONS.md).
It uses `x=r+Up`, old summary `s=Cr`, observed raw coordinates `r_I`, and a
fixed replacement footprint `J`:

```
r' = (I-P_J)r + E_J a,
p' = p+b,
s' = Cr'.
```

Once the logically correct replacement `a` and control change `b` are
determined from the available observations, the new exact certificate has a
singleton allowed family. Its value must be identical for all residuals that
produce the same observations. The old summary gives

```
s' = s - C P_J r + C E_J a.
```

Consequently the remaining cache-repair target is `C P_J r`. With
`H_I=[C;R_I]`, it is determined exactly when

```
row(C P_J) subseteq row(H_I).
```

This is I's additional future-cache condition, not its complete transition
theorem by itself. The separate physical feasibility condition
`col(L) subseteq col([U,E_J])` and present logical-output condition
`row(L+P_J) subseteq row(H_I)` remain necessary for the action `I+L`.
The intersection criterion does not remove them. Over a general field, I's
explicit linear construction supplies the selector, rather than relying on
a finite lookup table.

The blind-clear counterexample is preserved: with `C=(1,1)`, clearing the
first residual gives the correct current vector without reading it, but old
summary zero cannot distinguish `(0,0)` from `(1,-1)`. Their new exact
summaries differ. The singleton intersection is empty. A legal implementation
must acquire information, retain a different certificate or change the cache
contract. Merely calling the operation lazy cannot repair the exact cache.

### Later I continuation: the affine leaf is the actual domain

The subsequently published
`b3e9a72532474f62e3a9113552843ffa9e16531a`
[`ADAPTIVE-COMPLETION.md`](https://github.com/nazozero/nazo-state/blob/b3e9a72532474f62e3a9113552843ffa9e16531a/research/issue24-round5/theory/ADAPTIVE-COMPLETION.md)
gives a more concrete exact result for value-dependent write footprints.
On a leaf `r0+K`, it requires `(L+P_J)K=0`, `CP_J K=0`, and feasibility of
the particular center `(L+P_J)r0+LUp` in `col([U,E_J])`. The first two are
indistinguishability obligations; the third ensures a usable command exists
for the leaf. One must not reimpose the global fixed-footprint column
condition on each adaptive branch. Its finite minimax recurrence separately
charges raw reads and actual assignment stores while excluding, and naming,
the other implementation costs. The present elementary certificate
criterion claims neither priority over that linear characterization nor
an efficient implementation of its adaptive search.

## 4. Conservative TTL specialization and a tight information boundary

Use the monotone, clipped encoding `phi` from
[`OBSERVATION_GATES.md`](OBSERVATION_GATES.md). Finite deadlines never encode
to `M=2^63-1`; infinity does. For a cell state `S`, define

```
E(S) = min { phi(deadline(x)) : x in S },  min(empty) = M,
C(S) = { L : 0 <= L <= E(S) }.
```

Intersections of these allowed families are intervals. Zero is always legal,
so existence alone says almost nothing about a useful gate. The paid rule in
C4 maintains a particular precision: insert or replace by encoding `e` sets
`L'=min(L,e)`; deletion keeps `L`; an admitted exact native scan resets to
`E(S)`. A query rejects the cell only when `phi(now)<L`. Otherwise it inspects
native deadlines and removes exactly those that are due. The deadline
comparison and native destruction retain their original semantics.

**Sharp survivor bound.** Suppose at least one remaining owner is otherwise
unobserved, and the available deadline information is only a legal old bound
`L` and the incoming value `e`. Then `min(L,e)` is the largest universally
sound new lower bound for insertion/replacement. On deletion with an unknown
survivor, the largest universally sound bound is `L`.

Proof: the proposed updates preserve the inequality. Conversely, an
indistinguishable admitted state may have an unchanged survivor with encoding
exactly `L`; all other old encodings may be at least `L`. After adding `e`,
its minimum is `min(L,e)`. After deletion, its minimum can remain `L`.
Any larger output fails for that state. The statement concerns the declared
encoded-value domain and information set; extra known order or support facts
can change its optimum. QED.

Known empty support is an exact exception. Deleting the final owner proves
`E=M` without another deadline read. Inserting into a known empty cell or
replacing its sole owner proves `E=e`. Compact-prefix occupancy can reveal
these cases using existing location evidence. C4 deliberately does not add
these refinements after its tested source was prepared: they may save false
scans but introduce branches and extra certificate writes. Their correctness
is proved here; their physical benefit remains unmeasured.

This is not a quotient that retains only `L`. One record at deadline 2 and
one at deadline 3 can both have `L=1`, but their outputs at time 2 differ.
The native residual state is essential. Nor is zero an accepted performance
solution: it would generally force every cell to be inspected.

The restricted repair-charge lemma gives more than vacuous soundness. In the
injective, unclipped time domain, every post-refresh scan that finds no due
record can be charged to a distinct intervening deletion or extension that
invalidated the old minimum. The scan restores exactness before another such
charge is possible. Saturation and pre-anchor clipping remain correct but can
cause repeated false scans without further mutation, so they are explicitly
outside that amortized claim. Native records retain authority in both cases.

## 5. Q: intersect physical obligations before counting saved bits

For fixed exact native state `S`, let `F_j(S)` be the physical layouts that
satisfy obligation `j`. A single representation can satisfy all obligations
only when their common layout domain admits

```
F_joint(S) = intersection_j F_j(S) != empty.
```

Individual nonemptiness is insufficient. With two identities `a<b` and
`deadline(a)<deadline(b)`, fixing the minimum at slot 0 forces `(a,b)`.
Encoding a false continuation by a descending first pair forces `(b,a)`.
Each requirement is separately realizable, but their joint fiber is empty.
C1 avoids that conflict by allowing the minimum anywhere in the first pair.
C3's single-minimum family places the route pair at slots 1,2 for occupancy
at least three and pays explicit inactive-word exceptions below three.
The 61-bit packed control instead spends tag capacity on an argmin and route
bit. These are distinct ways of making the compatibility constraints feasible.

Q R2 is fixed at
`eebc84266b024631b0f0bb3d098c53e8f38a846f`,
[`POINTER_INTEGRATION.md`](https://github.com/nazozero/nazo-state/blob/eebc84266b024631b0f0bb3d098c53e8f38a846f/research/identity-projection-round5/publication/POINTER_INTEGRATION.md).
Its exact native-address identity lift supplies a strict current-owner order
even when full hashes collide and keys have no `Ord` implementation. C3
inherits that ordering lift while continuing to validate full hash and key on
lookup. It does not inherit Q's separate quartet algorithm or timing claims.

Static fiber compatibility is only the first gate. Dynamic commands must
remain sound for the entire observation fiber and within the paid movement
budget. The decoder also pays for the physical lines and dependency chain
that reveal the certificate. C3's one-owner minimum and Q's saved migration
hash reads are mathematical contributions to a cost model, not proofs of
complete-operation speedup.

## 6. P: support cuts constrain the domain, not the clock

P is fixed at `eaf4386f2fa3b5464b5caf9ff39373c3ba1d147b`, especially
[`LIFETIME_CUTS.md`](https://github.com/nazozero/nazo-state/blob/eaf4386f2fa3b5464b5caf9ff39373c3ba1d147b/research/native-lifetime/theory/LIFETIME_CUTS.md)
and its compatibility counterexamples. Under its declared no-resurrection
inheritance rule, a protected root cut `k` proves

```
S_j intersect O_k subseteq S_k,  for every future j >= k.
```

This restricts the admissible future-state domain: later roots cannot expose
an eligible old native identity that is absent from the cut support. The
collector can therefore retain the cut support when interpreting certain
unknown later-root observations. Resurrecting an old identity violates the
premise and destroys that conclusion; a larger scalar tag does not fix it.

The useful common structure is a sound implication under a declared domain
and a paid fallback when that implication is insufficient. The underlying
facts remain different. A deadline lower bound excludes *logical expiration*;
it does not exclude a continuing borrow of an expired owner. A root support
cut excludes *future access to eligible old identities* under P's acquisition
and inheritance protocol; it is not a clock bound or a durable commit. This
branch's guarded engine uses its actual locks and owned-return contract for
lifetime. It cannot import P's support theorem while omitting the acquisition
and reclamation mechanism that makes P's premises true.

### Later P continuation: certified candidate support is smaller still

The later fixed source
`952fc56362fba0abbf2261f271c47c6ad1fcaac6`
[`EDGE_SUPPORT.md`](https://github.com/nazozero/nazo-state/blob/952fc56362fba0abbf2261f271c47c6ad1fcaac6/research/native-lifetime/theory/EDGE_SUPPORT.md)
records exact deaths `D_i = S_(i-1) ∖ S_i` on successful publication edges.
A consumed death and no-resurrection prove absence from every current/future
root. Within this stricter candidate domain, current-support marking is
unnecessary: only historical permissions can still block a candidate.
The replacement work includes one-shot edge consumption, an exact owner
index, persistent pending death records, participant scans and historical
root membership checks. A death whose owner has not arrived must remain
pending; a previously consumed null-boundary edge cannot deliver it again.

Its
[`OWNERSHIP_RETURN.md`](https://github.com/nazozero/nazo-state/blob/952fc56362fba0abbf2261f271c47c6ad1fcaac6/research/native-lifetime/theory/OWNERSHIP_RETURN.md)
separates logical removal, continuing borrow permission and unique ownership.
A non-Clone removal ticket is a permission plus an extraction request, not
a duplicated owner. Collection and a further admitted scan may transfer
owned `(K,V)` only after conflicting permissions end. With edge deaths, both
the pending death and owner index entry must be removed before successful
owned return, just as before destruction; otherwise later address reuse
can turn stale death metadata into a false candidate for a new allocation.
Cached hashes attached to exact identities must remain stable for the
historical directory membership method to remain valid.

This is useful domain refinement in the repair language, not a new general
intersection theorem. The current guarded engine does not adopt that
collector, its ticket API or its conditional-publication progress contract.
Native permission evidence, expiry evidence and durable decision evidence
continue to have separate predicates and completion events.

## 7. Exactly-once effects and recovery retain their own observations

The available observation must include every result required by the admitted
API. It cannot silently identify two histories that differ in invocation of
a user `FnOnce` closure, owned return, destructor responsibility or durable
decision. If a speculative command is rejected, the selector theorem does
not authorize rerunning a user closure against a different state. More paid
native observations under the existing reservation can refine a choice;
repeating externally visible effects requires a different explicit contract.

Likewise, recovery cannot replace a logical origin with a volatile address
or gate. The lifecycle-residual construction retains the exact association
between key, payload origin and admitted transaction identity. It validates
complete frames and required incarnation references even when a later
payload decode is unnecessary. Physical order, a runtime time anchor and
conservative gate metadata may be rebuilt only because they are internal
representations of the same recovered logical state.

This factoring applies to the admitted complete-log and stable-codec domain.
It does not promise equivalence on historical schema-invalid payload bytes,
user-visible deserialization side effects or undecided concurrent durable
proposals. Equal present values do not prove equal origins, and a complete
synchronized proposal does not by itself prove that its publication won.
The original lifecycle/persistence evidence and independent reviews remain
the authority for those boundaries.

## 8. Unimplemented physical hypothesis: pack a support tile, not every row

C4 compares inline distributed gates against an additional compact gate
array with identical 48-bit fingerprints and eager/lazy policies. A possible
next experiment would separate scan support within a fixed-size tile:

```
8 cells * (4 fingerprints * 6 bytes + 4 owners * 8 bytes) = 448 bytes,
8 gates * 8 bytes                                         =  64 bytes,
total                                                    = 512 bytes.
```

On the executed eight-byte-pointer target, a tile could place eight gates in
one aligned 64-byte line followed by eight compact 56-byte rows. Each row can
hold four 48-bit fingerprints in three u64 words and four exact Box owners.
This retains the same 512 descriptor bytes as eight present 64-byte cells;
native allocations, overflow multiplicities, capacity rounding and shard
metadata remain additional. No pointer bits or native payload compression is
assumed.

A scan that rejects all eight cells could then inspect one gate line without
loading their locator/owner rows. This is a byte-layout possibility, not a
measured cache-miss claim. The tradeoff is explicit: among eight 56-byte rows
following an aligned gate line, six rows straddle a cache-line boundary.
The four fingerprints require extraction from three words, some fingerprint
groups straddle lines, route tests may touch the gate line separately, and
tile/row arithmetic plus gate-line coherence can add work. Which subset a
real lookup touches depends on its path and generated code. Partial final
tiles also waste capacity.

No tile controller, proof of complete operations, build or benchmark has
been executed here. C4's actual matched results must determine whether this
question merits implementation. Blocked and structure-of-arrays layouts are
established; the 512-byte accounting is a falsifiable project hypothesis,
not a worldwide-original layout claim or an accepted performance result.

## 9. Attribution and review boundaries

The intersection proof is elementary indistinguishability. Sound one-sided
abstractions and approximation order have long-established theory; a primary
antecedent is Cousot and Cousot,
[Abstract Interpretation, POPL 1977](https://www.di.ens.fr/~cousot/publications.www/CousotCousot-POPL-77-ACM-p238--252-1977.pdf).
No general theorem priority is asserted. The work here is the explicit
common repair question, the sharp TTL information boundary, incompatible
physical-fiber counterexample, guarded implementation consequences and
their paid full-engine test plan.

Review must check the declared observation domain, the distinction between
replacement certificates and state-relative commands, I's separate logical
conditions, the unknown-survivor premise, the clipping exception and the
non-transferability of TTL evidence into native lifetime or durability.
Independent review, finite execution and hardware results are distinct
evidence; none can be substituted for another.
