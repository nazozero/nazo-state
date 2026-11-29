# Prepared multi-state publication and minimum witness settlement

This extends the finite single-writer construction in `ANCHOR.md`; it does
not add a dynamic dictionary, a transactional read phase, `FnOnce`, value
reclamation or durable commit. All shared words are still scalar atomics,
all generations are fresh, and every new operation begins after the previous
one has settled.

## 1. Arbitrary prepared tree increments

Let the fixed tree-incidence decoder be `x=a+B c`. Prepare any nonzero edge
increment vector `q`; let `H=supp(q)` and `r=Bq`. The tree columns are
independent, so `q!=0` implies `r!=0`. Install every edge in `H` exactly once
with a shared fresh generation and its own nonzero `q_e`. Designate an edge
`a* in H` as the anchor and install it last. Each installation folds the
previous committed word before inserting the new term.

Before that final store, the anchor's generation is smaller than the new
generation, so none of the new terms contributes. The final anchor store
both installs its own coefficient and makes every new term committed.
Therefore the entire logical vector changes by exactly `r` at one atomic
store. Maximal-generation domination, collected local anchors, zero-delta
witnesses, and double-collection linearizability remain valid for unequal
edge deltas; no proof step requires them to be uniform along a path.

An arbitrary prepared target `x'` is representable iff its total XOR equals
the original total XOR. Its unique increment is obtained by subtree XOR:

```
q_(parent(v),v) = XOR_(u in subtree(v)) (x'_u + x_u).
```

This is `O(n)` work for the direct construction, which must be charged.
When the target is a permutation of the original distinct scalar handles,
exact label identity is preserved. Arbitrary zero-sum targets are a broader
scalar assignment model and may contain repeated labels; they must not be
misreported as native-identity-preserving dictionary operations.

For a batch described by several path exchanges, compose their exact
sequential target first, or add their prepared additive increments when
additive semantics are actually intended. Combine overlapping contributions
before publishing and skip edges with zero final increment. Publishing the
same edge twice under the same generation would invalidate the current
non-repetition and phase proofs.

## 2. Settlement is a cover of the logical residual

Put `R=supp(r)`. A set `S subseteq H` is a residual cover when every vertex
in `R` is incident to at least one edge in `S`. Let `tau` be the minimum
such cover size. Every vertex in `R` has an incident edge in `H`, so a
cover exists, and `tau>=1` for a nonzero tree increment.

Choose a minimum cover `S`, make any edge `a* in S` the last-installed
anchor, and clean every edge of `S` other than `a*` after commit. Then all
quiescent point queries are local:

- A vertex incident to the anchor observes the anchor's committed generation
  in its own validated footprint.
- A vertex incident to a cleaned edge has a zero-delta maximum witness.
- A touched vertex incident to neither has lost none of its new-generation
  terms. Its residual is the original `r_v`, which is zero because the
  nonzero residual vertices were covered.
- An untouched vertex retains its previous settled certificate.

Induction gives the same property after any sequence of such prepared
updates. The store count is

```
|H| installation stores (including the final committing anchor)
    + (tau-1) settlement stores.
```

The total fixed scalar storage remains one packed word per edge; no
per-operation descriptor or global publication word appears. Prepared
increment storage, cover construction, route/order storage and reader
validation remain separate costs. An arbitrary installation order can
expose many residual vertices; the single-path two/four transient bound is
not transferred to general batches.

### Restricted optimum

In this specific decoder grammar, any final zero-additional-anchor-load
configuration must cover every nonzero residual vertex with either the
observed anchor or a cleaned incident edge. Otherwise that vertex retains
a nonzero maximum coefficient, no zero witness, and no local anchor.
Its chosen decoder necessarily performs the additional anchor load.

Thus `K union {a*}` is a residual cover for any successful cleanup set `K`.
Consequently `|K|+1>=tau`, and the construction attains `|K|=tau-1`.
This is an optimum within the explicit anchor/cleanup/decoder family,
not a general lower bound on all state representations or synchronization.

## 3. Exact cover size by a matching

Let `H[R]` be the graph whose vertices are the residual vertices and whose
edges are those allowed nonzero-increment edges with both endpoints in
`R`. Let `nu` be its maximum matching size. Then

```
tau = |R| - nu.
```

Upper bound: use the matching's `nu` edges to cover `2nu` residual vertices.
For each unmatched residual vertex choose any incident edge in `H`. Two
unmatched residual vertices cannot be adjacent in `H[R]`, since the
matching would then not be maximal. Therefore these additional choices
can be counted one per uncovered vertex, giving at most
`nu+(|R|-2nu)=|R|-nu` edges. If any duplicate selection lowered the count,
the upper bound would only improve.

Lower bound: reduce any cover to an inclusion-minimal cover. Every
remaining edge has a private endpoint in `R` that no other selected edge
covers; otherwise it could be removed. Thus no selected edge can join two
vertices of selected degree at least two, and the selected graph is a
disjoint union of stars. A star centered outside `R` covers as many
residual vertices as it has edges, saving nothing. A star entirely in
`R` covers one more residual vertex than its number of edges, saving one.
(An outside leaf at a nontrivial star would violate private-endpoint
minimality.) Choose one edge from each all-`R` star. They form a matching,
so the number of saved edges is at most `nu`. Every cover therefore has
at least `|R|-nu` edges, proving equality.

This is the classical matching/edge-cover relationship applied to the
explicit residual-witness interface, not a new matching theorem. In the
tree model `H[R]` is a forest, so a maximum matching can be found in linear
work by a tree dynamic program or an exchange-justified leaf procedure.
The executable finite check below uses an independent exhaustive matching
recurrence and enumerates every cover, rather than relying on that claim
as an implementation shortcut.

For a uniform path, `R={s,t}`. If its length is one, `nu=1`, `tau=1`, and
no settlement is needed. For length greater than one, `nu=0`, `tau=2`, and
one settlement store suffices. This recovers the anchor prototype's
one-path result as a special case.

## 4. Parameterized atomic packing

The current prototype uses 16 bits each for base, delta, generation and
anchor address. That layout is explicit and convenient, not a necessary
65,535-operation mathematical ceiling. In a `W`-bit packed atomic word,
one sufficient family is

```
2w + q + a <= W,
a >= ceil(log2(max(1, |E|))).
```

Here labels/deltas use `w` bits, generations use `q` bits and an edge address
uses `a` bits. For at most 256 edges and 16-bit scalar labels, a 64-bit
word can use an 8-bit anchor and 24-bit generation, giving a finite horizon
of `2^24-1` modifying generations. The existing Rust source does not
implement that alternate packing. No choice of finite fields supplies
unbounded tag reuse under arbitrary pauses without another proof.

Fixed graph-size specialization is a representation parameter, not a
deletion/reinsertion or growing-topology result. The one-vertex graph has no
nonzero tree increment and needs neither an anchor nor a generation.

## 5. Finite independent acceptance check

`verify_batch.py` uses only Python's standard library. It independently
computes incidence, all cleanup covers and a maximum matching recurrence.
For small trees it checks weighted nonuniform increments, the exact cover
formula, every split installation/commit/settlement state, and local
decoding after settlement. A second family constructs targets as exact
permutations of distinct labels and solves the subtree increment rather
than assuming arbitrary scalar targets preserve identity.

The receipt distinguishes these model families and records operation counts.
Enumeration supplies finite controls; the parameterized proofs above are
the arbitrary-size argument. It neither executes the Rust batch algorithm
(none is yet implemented) nor proves weak-memory or native-value safety.
