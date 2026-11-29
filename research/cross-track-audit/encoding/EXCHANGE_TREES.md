# Exchange orbits and a three-probe tree construction

Status: cross-track derivation, with complete elementary proofs; finite checks
are recorded in `verify_encoding.py` and its receipt. These are classical
linear/group/graph ingredients assembled as a new discriminator within this
research program. No global originality or engine-performance claim is made.

## 1. Reachable exchanges quantify the rank premise

Let G be a fixed undirected graph on n logical positions, with c connected
components. Start with n distinct field labels. Suppose the internal invariant
permits swaps along every edge of G and is closed under every finite sequence
of these swaps. The reachable orbit consists exactly of the permutations of
initial labels independently within each connected component.

Proof: an edge swap cannot move a label between components. In a connected
component, swaps along a path generate a swap of its two endpoints (walk the
label along the path and undo the intermediate exchanges). Endpoint swaps
generate every permutation. Thus no smaller orbit is closed under all these
allowed exchanges.

Over any field, the affine hull of that orbit is exactly the set whose label
sum is fixed separately in every component. Its dimension is n-c.
Every reachable vector has the required component sums. Conversely, swapping
any unequal pair of labels inside one component yields a nonzero scalar
multiple of e_i-e_j. These differences span that component's zero-sum space
of dimension |C|-1; summing over components gives n-c.

Therefore a fixed affine decoder for the whole reachable orbit needs rank at
least n-c. This generalizes #18's n-1 all-permutation result and gives an exact
meaning to the suggestion in #3/#16 to restrict reachable internal layouts.
A restriction only saves rank while it leaves genuinely disconnected exchange
components. If an implementation later needs exchanges connecting them, that
larger reachable orbit must be charged. This is a statement about internal
label permutations, not permission to remove externally legal dictionary
operations; the key-to-row and slot-selection algorithm must prove that its
restricted internal orbit can still realize all public operations.

## 2. A constructive three-probe escape from the two-probe rigidity

Let T be a fixed tree with n logical vertices and n-1 edges. Give each edge e
one stored field symbol z_e in characteristic two. Let B be the binary vertex-
edge incidence matrix: B_ve=1 exactly when vertex v touches edge e. Fix an
affine offset b whose coordinate sum equals the common sum S of the n labels.
For example, choose b_root=S and all other entries zero. Decode

    x_v = b_v XOR (XOR over e incident to v of z_e).

Every column has two ones, so every decoded vector sums to S. The incidence
matrix of a connected tree has rank n-1, hence its image is the zero-sum
hyperplane; a direct proof is also given by the following explicit encoder.

Root T. For every parent-child edge e, store

    z_e = XOR over vertices v in the child's subtree of (x_v XOR b_v).

At a nonroot vertex the child-subtree contributions cancel from the parent-
edge contribution, leaving x_v XOR b_v. At the root, total sum(x XOR b)=0
gives the same identity. Thus every permitted permutation is represented,
with exactly the minimum n-1 symbols and no gauge redundancy.

Now swap the unequal labels at vertices i and j and put delta=x_i XOR x_j.
Toggle by delta every stored edge on the unique i-to-j path, and no other
edge. Each internal path vertex sees two toggles which cancel; the two
endpoints see exactly one. Therefore precisely x_i and x_j exchange values.
The repair is unique because the tree-incidence columns are independent.
Its cost is exactly distance_T(i,j).

For a binary heap-shaped tree, maximum degree is at most three. Every label
query therefore reads at most three stored symbols; the worst legal swap
changes at most 2 floor(log2 n) symbols. All n-1 symbols remain necessary.
The encoder is O(n) field operations; deriving a path by following fixed
parent indices costs O(log n) and requires no mutable row-directory metadata
when logical row IDs are already supplied. External key-to-row lookup remains
an unsolved additional dictionary cost.

This is an explicit scope counterexample to extending the two-XOR-probe
linear-cost theorem to three probes. It also separates a mathematical cost
from a prototype representation cost: two probes plus minimum permutation
rank forces a cycle; three probes permit branching and logarithmic path repair.
For n=4, the star's center query uses three cells and every swap changes at
most two cells, whereas a grounded two-probe code has a swap changing all
three stored cells.

## 3. A matching structural limit inside tree-incidence codes

If every stored coordinate participates in exactly two output equations,
there are n-1 stored coordinates, and the decoder has rank n-1, its column
graph on n logical vertices is a tree (connected n-vertex/n-1-edge graph).
In this representation class, every pair swap must change exactly the path
between its endpoints. The worst swap is therefore the tree diameter.

With maximum output query support Delta>=3, a tree's maximum degree is at
most Delta. If diameter is D, choose any vertex. All n vertices lie within
distance D, and the elementary breadth bound gives

    n <= 1 + Delta * sum_{k=0}^{D-1} (Delta-1)^k.

Consequently D is Omega(log_{Delta-1} n) for fixed Delta. A balanced bounded-
degree tree attains O(log n), so the logarithmic order is optimal inside this
column-weight-two minimum-rank class. This is not a lower bound for general
three-probe binary matrices with high column weight, nonbinary coefficients,
nonlinear encodings, or adaptive decoders.

For Delta=2 a connected tree is a path and diameter=n-1, recovering the
minimum-cell two-probe cost from the transposed-incidence viewpoint. The
companion rigidity theorem is stronger: it derives the cycle form directly
from row sparsity and minimum rank, without assuming column weight two in
advance.

## 4. Where this could matter, and what it does not solve

This construction saves one field symbol per connected exchange component.
That can be physically irrelevant after packing: #18's eight 3-bit labels
need 24 versus 21 logical bits and both fit in three bytes. The proof remains
valid even when that first example is not an engineering win. It is a small,
verifiable representation result suitable for investigating more useful
constraints or different query families, not a reason to integrate an engine.

Further open work should derive a real arbitrary-key locator whose maintained
assignment orbit, query footprint, repair footprint and publication protocol
are all explicit. A forest of small exchange components saves one symbol per
component and bounds path repairs, but membership in those components and
cross-component churn can reintroduce state and work. The external API cannot
be narrowed to justify the internal invariant.

No concurrency protocol follows from the endpoint identities. Partial path
writes temporarily perturb intermediate decoded labels. Fixed logical IDs
also do not solve owned-value lifetime, dynamic directory migration, TTL,
transactions, or stable-before-publication. Those are precisely the cross-
track obligations to be carried into the next model.

## Sources within the frozen research corpus

- #3 `5fc11dd75f7d51daad150d85bee7c238cb87e671`: `ORIGIN_MOVEMENT.md`,
  `theory/FINITE_K4.md` (internal placement and movement models).
- #16 `01e9e2854fe21bc0289307db580907ab8b51921b`: `RANK_THEOREM.md`
  (closed reachable state families, rank-context restriction and obstruction).
- #18 `ab9326a93272ba72ffbbf5184d9ee17a2ba768be`: `SLOT_LABEL_SPAN.md`,
  `SPARSE_BOUNDARY.md`, `SPARSE_REPAIR.md` (permutation span and graph algebra).

The proofs above are complete derivations; cited corpus files support their
premises and the provenance of the connection, not a claim that they already
contain these exact combined statements.
