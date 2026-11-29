# Current incidence coordinates with bounded local repair

Date: 2026-11-29. Construction authored by the hardware/prototype agent,
with root-selected scope and extensions, pending separate independent review.
Proof draft developed after the R5 source freeze. It is
**outside R5** and makes no execution or performance claim. A separately
frozen `boundary/` witness will test the fixed balanced-tree construction
below; the path/Fenwick alternative remains proof-only. This note derives an elementary difference/
ancestral-sum factorization; it does not claim priority for finite
differences, prefix sums, Fenwick trees or lazy tags.

## 1. Which dense cost is being removed?

Use the native state and ring semantics of
`DYNAMIC-MEMBERSHIP.md`. H[h,j] is the current key-incidence count
mapped into the ring, never the authority for key existence or ownership.
For x[k]=r[k]+p[row(k)] and residual column sum s[h],

    column(h) = s[h] + sum_j H[h,j] p[j].                 (1)

R5 chooses H=J+E and scans each current nonzero E[h,j]. If H=0 then E=-J
is dense, even though the required control contribution H p is zero.
Neither the mathematical rank nor the information required by this column
query forces that scan. Conversely H can be irregular and require many
terms in the next representation. There is no uniformly good reference
being selected for free.

The new choice represents the **current H itself** by adjacent differences
in a fixed, declared order of row labels. A large constant block is one
or two boundaries regardless of how many entries in it are nonzero.
Individual native membership changes alter only neighboring boundaries.
This replaces the coefficient basis; it does not choose between sparse
and dense containers at a threshold.

## 2. Path derivative and exact local repair

Fix labels j=0,...,a-1 and put H[h,-1]=0. Define

    d[h,j] = H[h,j] - H[h,j-1],
    q[j]   = sum_(i=j)^(a-1) p[i].                       (2)

**Theorem 1 (current-boundary evaluation).** Over any unital commutative
ring, for every H and p,

    H[h,:] p = sum_j d[h,j] q[j].                       (3)

Changing only H[h,j] by delta changes only

    d[h,j] += delta,
    d[h,j+1] -= delta       if j+1<a.                   (4)

**Proof.** Telescoping gives H[h,i]=sum_(j<=i)d[h,j]. Interchanging the
two finite sums yields (3). Each H[h,j] occurs with coefficient +1 in
its own difference and -1 in its immediate successor; it occurs nowhere
else, proving (4). In characteristic two the two changes are toggles.
The last label has no stored terminal boundary: its suffix already ends
at a, so no missing cancellation is required.

For the native-key operations:

- Insert/delete retain r=v-p[j] and the original residual-sum repair, and
  apply (4) with +1/-1 at the affected incidence cell.
- Relabel retains the original r'=r+p[old]-p[new] repair and applies (4)
  at old/new incidences: at most four derivative-entry modifications.
  Coincident positions cancel algebraically; no special history exists.
- Point set/increment changes one residual and its s, with no derivative
  or p change.
- Feedback reads (1),(3), computes one pre-state delta, changes p[j], and
  repairs only the chosen control-sum structure. Native records and their
  boundaries do not change during feedback.

Duplicate inserts and missing-key operations make no derivative changes.
Two distinct keys in one cell can cancel in H without either key being
removed. An empty map has all d=0, even if p is nonzero. A new incarnation
still compensates its old row tag. These are inherited lifecycle obligations,
not additional algebraic assumptions.

**Corollary 1.** The native state plus current d and an exact sum structure
is closed under arbitrary finite histories of these operations. Arbitrary
dense numeric values are allowed. A small boundary count is a property of
current incidence geometry, not of the numeric values or history length.

## 3. A minimal path implementation and its complete costs

Keep p in its native row-tag array and a Fenwick representation of its
prefix sums. A suffix is total-prefix(j), so the existing tree alone can
provide it with at most two logarithmic prefix walks. Alternatively cache
the one total, paying one scalar update per tag change; that is a declared
extra cell, not a free input. The witness may use either exact choice.

Let b[h]=|supp d[h,:]|, B=sum_h b[h], and L=1+ceil(log2 a).
Each sum query and tag update takes O(L) arithmetic/memory steps. With a
balanced set/map storing current derivative support:

| Operation | Numeric/index work in addition to the ordinary exact-key lookup |
| --- | --- |
| Raw read | one residual and one tag |
| Point set/increment | one residual and one residual-column repair |
| Insert/delete | original residual repair and at most two current-boundary updates |
| Relabel | original tag/residual repairs and at most four boundary updates |
| Column h | O(1+b[h] L) arithmetic plus traversal of its b[h] boundary entries |
| Row feedback using h | O(1+(b[h]+1)L), including one tag/Fenwick update |

Boundary-map operations retain their ordinary logarithmic search,
allocation and deallocation costs. The native map retains hashing, exact
equality, key/label storage and payload ownership. A path witness stores
|K| residuals, a tags, b residual-column sums, a+1 Fenwick slots, and B
nonzero derivatives/addresses, plus container metadata and native payloads.
Fenwick values and derivatives are derived caches, not independent logical
information. It does not compress arbitrary readable values below |K|.

All-one incidence rows have one boundary; zero rows have none. One ordinary
interval has at most two boundaries. A cyclic interval that wraps past the
last label has at most three under this fixed, non-cyclic derivative.
For an initial family with B0 boundaries and t current cell deviations,

    B <= B0 + 2t,                                        (5)

because each deviation can contribute only its two adjacent differences.
Cancellation may make the result smaller. A history bound is not needed:
t concerns current deviations. Adversarial irregular incidence can give
b[h]=Theta(a), so this evaluator can be worse than directly scanning H[h,:].
Even pure point workloads still pay whatever column query the declared
operation includes; the transformed decoder's cost cannot be omitted.

## 4. A stronger fixed-tree factorization (selected for the new witness)

The same calculation identifies a structural tradeoff rather than only
one data structure. Fix a rooted tree T whose a nodes are the actual row
labels. Let parent(v) be undefined at the root, with coefficient value zero
there. Put

    d[h,v] = H[h,v] - H[h,parent(v)],
    z[v]   = sum_(j in subtree(v)) p[j].                 (6)

**Theorem 2 (tree support rule).** Then

    H[h,:] p = sum_v d[h,v] z[v].                       (7)

An incidence change at label j modifies d[h,j] and d[h,c] for each child
c of j. A tag change at j modifies z[v] for exactly the ancestors v of j,
including j itself.

**Proof.** Each H[h,j] is the telescoping sum of differences along the
root-to-j path. Summing against p[j] groups descendants under each v and
gives (7). In (6), H[h,j] appears positively in its own difference and
negatively in the differences at its children. The ancestor rule is exactly
the definition of subtree sum.

Define L as the maximum **number of vertices**, including the root, on
a root-to-node path. If T has maximum child count Delta, current membership repair
needs at most Delta+1 derivative changes, tag updates need at most L sum
writes, and column queries need b[h] sum reads. A balanced binary tree
therefore gives **at most three** derivative changes per incidence,
O(log a) tag writes and O(1+b[h]) column arithmetic. A row that is constant
on components separated by c tree edges has at most c+1 boundaries.

This explicitly constrains query support, update support and native
membership repair at once. The chosen tree determines which dense shapes
are easy. A subtree indicator has one boundary; an arbitrary ordering of
an interval need not. No universal tree makes every H row simple.

In matrix form, D[v,j]=1 when v is an ancestor of j and zero otherwise.
D is invertible after topological ordering, and H=d D. The control summary
dimension is a, not a purported small rank. Its columns have at most L
nonzeros, the changed-incidence derivative has at most Delta+1 nonzeros,
and each observation uses its current sparse d row. This is a concrete
full-dimensional, low-support endpoint of H=A D+S. It supplements, rather
than refutes, the source-free rank bound and the original low-rank route.

For a supplied decomposition H=A D0+S, one may retain D0 p and represent
S by these tree differences with additional subtree sums. This is exact,
but both structures' storage/read/write supports count. If A D0 is itself
simple in the derivative basis, the coefficients can instead be combined
in that one basis. For J plus -J, both occupy only the root coefficient;
their cancellation is local per observation row. There is no need for ab
explicit exception rewrites once that structured description is supplied.

### 4.1 One transform controls four support costs

The general algebra is transparent. For a supplied invertible a-by-a
matrix T, retain

    z=Tp,             d=H T^(-1).                       (8)

Then H p=d z. A tag change p[j]+=delta repairs z by column j of T.
An incidence change H[h,j]+=epsilon repairs d[h,:] by epsilon times
row j of T^(-1). Column h reads support(d[h,:]). If a separate p cache
is omitted, obtaining p[j] reads row j of T^(-1) against z. Thus the
same inverse row controls both native membership repair and raw tag
reconstruction. Transform discovery, coefficients and indices remain costs.

For the tree transform, z[v] is the subtree sum and

    p[v] = z[v] - sum_(c a child of v) z[c].             (9)

Its inverse rows have at most Delta+1 nonzeros; its columns have at most
L nonzeros. The single selected witness retains p anyway as a **redundant
locality cache**, keeping the same one-tag native read path as the peers.
Both the a cached tags and a subtree sums are charged. This is not a
minimal-coordinate claim; omitting p trades its storage for up to three
sum probes in the binary-tree case and would be a different experiment.

A new invertible chart T' requires exactly

    z' = T' T^(-1) z,
    d' = d T (T')^(-1).                                 (10)

These equations preserve H and p but do not imply cheap conversion.
Constructing the transformed coefficients can create dense d', and
computing z' can require many old-control reads. Supplied compact common
substructure can reduce that work; arbitrary chart selection cannot be
treated as free. No general-T or dynamic-chart implementation is proposed.

### 4.2 A lower tradeoff inside this tree family

A rooted tree of maximum child count Delta and at most L vertices on
each root-to-node path contains at most

    a <= 1+Delta+...+Delta^(L-1).                        (11)

Each level has at most Delta times the preceding level's capacity, which
proves (11). For fixed Delta>=2 this forces logarithmic worst-case tag
repair depth as a grows. A path has Delta=1 and L>=a; a star has L=2
but Delta=a-1, permitting a large membership-repair cost at its root.
The balanced binary choice attains logarithmic height with inverse-row
support at most three. This is a lower tradeoff **within these tree
transforms and their explicit ancestor updates**, not a general dynamic
data-structure or cell-probe lower bound.

### 4.3 Rank and this coordinate support are different parameters

Two exact examples expose both directions over GF(2). They are proof-only
examples, not additional executable families or measurement claims.

First let a be even and H=J+I be square. If (J+I)y=0 then
y=(sum_j y[j])1. Summing its a coordinates gives sum_j y[j]=0, because a
is even, hence y=0. Thus H has full rank a. Each row is the sum of the
all-one vector and one coordinate impulse. The former has only its root
tree derivative; the latter has derivatives only at its own node and its
children. Every row therefore has derivative support at most Delta+2,
at most four for a binary tree, with possible additional cancellation.
Full rank does not force a large query support in these coordinates.

Conversely take a tree with a>=2 and set v[j]=depth(j) modulo two, where
depth counts edges from the root. Let every observation row of H equal
this same nonzero vector v. H has rank one, yet d[h,root]=0 and
d[h,j]=1 at every nonroot node because parent/child depth parities differ.
Each query in this selected decoder therefore traverses a-1 coefficients.
A source-free rank-one factorization would instead keep the one sum v p,
whose point-tag update support is at most one. The chosen tree is thus
provably a poor coordinate system for this rank-one family; no general
optimality or automatic favorable-basis discovery follows from Theorem 2.

## 5. Conversion, discovery and a precise obstruction

Initialization must establish the true native key map. Processing each
successful insertion using (4) or its tree version builds the exact current
derivative locally, with no prediction about eventual sparsity. The dense
native construction/destruction costs remain charged even when H is zero.
An initializer describing two complete native grids makes H=0 algebraically,
but still owns twice as many exact records; parity does not erase them.

Given an existing explicit E=H-J list, conversion can process every stored
exception plus the one root boundary per reference row. For the path or a
fixed bounded-child-count tree this is O(b+|E|) local coefficient work
before map costs, and may be Theta(ab). For general Delta, each processed
exception may generate Delta+1 derivative modifications; that fanout and
the resulting output support must also be charged. That is a
charged one-time conversion; the future local rules do not refund it.
Given verified path intervals for the path basis, or supplied subtree/
component boundaries for the selected tree, construction can instead be
proportional to the descriptor and its generated support. Descriptor
parsing, verification and construction of the actual native keys still
count. An arbitrary compact set or numeric-label interval need not have
small support in the chosen tree: the heap-order interval containing all
nonleaf nodes can have a root boundary and a boundary at every leaf.
That Theta(a) output is charged even though the interval descriptor is
constant-sized. Compact input alone is not a cheap conversion certificate.

**Proposition 3 (no free raw-matrix discovery).** In a deterministic exact
entry-probe model, an algorithm receiving an arbitrary unknown a-by-b
binary matrix as raw entries and no certified summary must inspect every
entry on the zero-matrix input to certify that it is zero, or to produce
its exact complete derivative.

**Proof.** If cell (h,j) is unprobed, changing only it from zero to one
preserves the algorithm's complete read transcript but changes both the
matrix and its invertible difference transform. Its answer would be wrong
on one of the two inputs. Thus the all-zero transcript needs ab probes.
With packed words the corresponding bound is on words covering all bits;
it is not a claim of ab machine instructions in that model.

The native key map already contains incidence information. The proposition
does not demand ab additional cache bits or probes when a maintained exact
summary, trusted descriptor, or per-key update stream already supplies it.
Maintaining current derivatives incrementally is precisely such a different
information interface. Nor does it require an empty-map query to scan a
matrix: exact cardinality already certifies emptiness.

Changing the declared label order or tree is a representation conversion.
For an adjacent swap of two labels with certified identical whole incidence
columns, H's ordered coefficients are unchanged; swapping their tag values
in the sum structure costs its ordinary two point repairs and updating the
label-position map. Discovering or maintaining that whole-column equality
certificate is separate. Without it, the swap can change boundaries in
every observation row; a local descriptor in label space is not a guarantee
of constant metadata repair. General regrouping is not included in the
constant-cost native membership theorem.

## 6. New executable discriminator and remaining scope

The selected new witness is one fixed balanced heap tree, using the unchanged
native exact-key/boxed-payload interface from `dynamic/`. Compare it with
the unchanged eager row-tag peer and fixed-J reference peer in a **new**
executable. Retain dense constant, zero, one-subtree, cyclic interval and seeded irregular
incidence families; arbitrary values, point writes and membership churn
remain present. Count actual current boundaries independently of the timed
candidate. Require an independent literal-key oracle, exact payload/drop
checks, frozen sources and the real native memory operations in codegen.

No timing, compiler success, concurrency, durable transaction, TTL discovery
or automatic layout-selection result is asserted by this note. The precise
prospective result is a closed current-incidence coordinate system with
bounded local repair, and a proved distinction between descriptor-supplied
structure, incremental maintenance, and expensive discovery/conversion.
