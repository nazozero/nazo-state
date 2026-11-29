# Observable residuals and replacement without settlement stores

This is a theoretical corollary of `ANCHOR.md` and `BATCH.md`, discovered while
reviewing the balancing-coordinate interface in `DYNAMIC_INTERFACE.md`. It
extends the prepared scalar model. The Rust implementation is the specialized
`new_balanced` / `begin_replace` interface in `prototype/src/anchor.rs`.
The source is saved before its independent expanded acceptance run; consult the
result receipts for the exact source checkpoint and executed evidence.

## 1. Cover only the coordinates that are actually queried

Fix a tree with incidence matrix B over XOR words, encoded labels
`x=a+B c`, and a fixed public query domain `Q subseteq V`. Some coordinates
may be internal mathematical state and never queried through the public
interface. For a prepared nonzero increment q, let

```
H = supp(q)
r = B q
R_Q = supp(r) intersect Q.
```

Assume `R_Q` is nonempty. Choose nonzero-increment edges S that cover every
vertex of `R_Q`. Choose an edge of S as the anchor, install it last, and
settle the other edges of S after commit. All shared words, generations,
validation and anchor rules are exactly those of `ANCHOR.md`.

**Observable-cover theorem.** If all public queries were local at the previous
quiescent state, they are local again after this update and its selected
settlement. Here *local* means no additional anchor load outside the query's
incident edge collection; the validation collection is still required.

Proof. A public vertex incident to the anchor sees its phase in the collected
anchor word. A public vertex incident to a settled edge has a maximum-generation
zero-delta witness. A touched public vertex incident to neither retains all
its new-generation increments. Its residual equals `r_v`; if that were nonzero,
v would belong to `R_Q` and would have been covered. Its maximum residual is
therefore zero and no phase lookup is needed. An untouched public vertex retains
its previous local interpretation. These four cases exhaust Q. Induction
establishes the statement for any admitted serial sequence. No assertion about
the additional-load cost of a vertex outside Q is needed.

The matching formula in `BATCH.md` applies with `R_Q` in place of R:

```
tau_Q = |R_Q| - maximum_matching_size(H[R_Q]).
settlement stores = tau_Q - 1.
```

Every visible residual vertex has an incident edge in H, so a cover exists.
The matching/cover argument does not require the subset being covered to be
the entire support of Bq. This remains a restricted optimum for the stated
anchor/zero-witness decoder grammar. It is not a synchronization lower bound.
If `R_Q` is empty, this particular formula does not select an anchor: internal
maintenance needs its own explicit purpose and construction; `tau_Q-1` must
not be read as a negative store count.

## 2. One balancing coordinate removes the visible fixed-XOR restriction

Let h be one fixed hidden vertex, `Q=V\{h}`, and fix the total XOR S. Given
arbitrary visible scalar coordinates, define

```
x_h = S XOR (XOR over v in Q of x_v).
```

For a requested visible replacement `x_v -> y`, define `delta=x_v XOR y`.
If delta is zero, the operation is a no-op and needs no modifying generation
or edge store. Otherwise, put delta on every edge of the unique h-to-v path
and zero elsewhere. Its incidence boundary is

```
B q = delta * (e_h + e_v).
```

Thus v becomes y, h changes by delta, every other visible coordinate remains
unchanged, and the full vector keeps total XOR S. The hidden coordinate is
an algebraic word; it is never used as a native object handle.

The observable residual support is just `{v}`. Choose the path edge incident
to v as the anchor and install it last. Then `tau_Q=1`. There is no edge to
settle after commit.

**Replacement theorem.** A nontrivial prepared visible replacement on a path
of length L uses exactly L data-word installation stores, with the last store
also being its logical commit. It needs zero separate phase stores and zero
settlement stores. Every visible quiescent query uses its incident edge words
and their validation only.

The intermediate-state interpretation is still exact. Before the anchor
installation, its generation is below the current generation and all new
terms decode as pending, so the old logical vector is exposed. At the final
installation, every path increment exists and the anchor simultaneously
certifies them, exposing the complete new vector. No final anchor-free raw
decode of a partial path is being granted.

For the quiescent cost, v contains its own anchor. Every other visible vertex
on the path is internal and has two equal new-generation increments, which
cancel. Vertices off the path were not modified. This is also a direct proof
of the observable-cover induction for the one-replacement case.

## 3. Why retained hidden terms and later replacements are safe

### Root specialization with one visible unresolved boundary

When the hidden coordinate is the existing root 0, the target-adjacent anchor
is known directly: its edge index is `v-1` in the fixed arithmetic tree. Start
at `parent(v)`, install each parent edge while walking upward to 0, then install
the anchor last. This is the two-ended path traversal with that known anchor
deferred. It uses constant scratch and needs no endpoint-discovery preflight
or allocated descending path. The Rust replacement interface uses this
specialized route; generic endpoint swaps still charge their preflight.

At any proper nonempty prefix of the upward walk, the written segment has
boundary `{parent(v), current_ancestor}`. The first boundary vertex has the
old anchor in its own incident collection and can determine the pending phase
locally; the other boundary vertex is the only possible visible reader that
needs an extra anchor load. If either boundary is root 0, it is hidden. At
completion, the target's own anchor supplies its phase, internal coefficients
cancel, and no visible extra load remains. Consequently at most one visible
vertex requires an extra anchor observation in any coherent intermediate
state of this specialized walk. This does not bound retries of moving readers.

### Later generations

The hidden endpoint can retain a nonzero coefficient and may require an
additional anchor read if it were queried. This is intentional and explicitly
outside the public query domain. Its committed contribution remains in its
incident words; it is not silently discarded or assigned zero cost.

When a later operation touches an edge, it folds that edge's previous committed
delta into its base and writes its own fresh generation once. The single writer
starts the later operation only after the former anchor was installed. Hence
every older generation is committed even though its terms were not physically
settled. Generational domination and the anchor-generation comparison therefore
remain valid. No list of old descriptors or residual positions accumulates:
each edge retains exactly one base, delta, generation and anchor address.

In this variant, an edge is written at most once per modifying generation and
generations strictly increase on successive writes to that edge. Equal first
and validation words cannot hide an intervening write while generations do not
wrap. The usual common-interval argument binds the incident collection; an
additional remote anchor observation is taken inside that interval. The reader
may pause across any number of later replacements allowed by the remaining
generation budget, but a changed incident word forces a retry. This is a finite-generation statement, not a
solution for unbounded tag reuse.

The public query domain must remain fixed. Making h observable later requires
reconsidering its settlement and interpretation costs. Likewise, using h as a
normal native row without changing the representation would violate the
interface. The negative finite control retains a state in which all visible
queries are local but h performs an additional anchor load.

## 4. Complete costs and unresolved interfaces

With N visible positions, the construction has N+1 vertices and N stored edge
words. The balancing coordinate therefore costs one additional edge word
relative to the N-visible-position fixed-sum tree. It removes the original
one-symbol saving. Base/delta/generation/anchor widths and their finite horizon
must fit the actual atomic word; the parameterization in `BATCH.md` still
applies.

L stores count only shared data-word installations. They do not erase operand
reading, delta preparation, finding the path and its final anchor, private
writer state, allocation or scratch in a particular route implementation,
validation loads, or hardware costs of atomic stores. On a degree-three tree,
a successful visible scalar-read attempt uses at most six incident-word loads
for collection and validation, plus at most one remote anchor load during an
interleaved update. At quiescence the extra load is zero. No wait-free bound
independent of the intervening writes is established here.

Visible zero can denote absence in a fixed-capacity scalar model, and other
visible words can be exact immutable object handles. That does not locate an
arbitrary key, select a free row, compare exact keys on a miss, grow the tree,
or manage handle reuse. Replacing a locator does not establish that an old
borrowed object can be reclaimed. FnOnce staging, panic abort, mutable values,
exact TTL and stable-log-before-anchor durability are separate obligations.

All replacements share the hidden mathematical coordinate and can share path
edges. The two-color result with disjoint logical domains must not be imported
unchanged. Prepared visible replacements may commute in a suitably restricted
observational model, but concurrent admission, physical ownership and shared
path updates still need a separate proof and representation.

## 5. Finite acceptance scope

`checker/observable_boundary.py` checks all replacement-request sequences of
lengths one and two for total tree sizes 3 through 9, visible target values
0 through 3, and two explicit hidden-coordinate positions (root and final
vertex). Both ordered and two-ended path traversals are included; the anchor
is always the edge next to the visible target and is deferred until last.
Every intermediate coherent scalar state is compared with a direct logical
array, including the hidden balancing word. Only visible queries are required
to have zero additional loads at quiescence. No-op replacements are included.

The receipt must distinguish this finite evidence from the parameterized
proof above. The checker is not a Rust replacement API or a dynamic-key engine.
