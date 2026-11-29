# Independent review: current incidence coordinates

Date: 2026-11-29, Asia/Shanghai. Review of
`theory/INCIDENCE-COORDINATES.md`, authored by the hardware/prototype agent
with root-selected scope. This reviewer independently reconstructed the
path/tree and general-transform equations, support bounds and counterexamples.
No executable code, finite test, benchmark or proof kernel was run in this
review. Source/runtime audit belongs to a separate reviewer and receipt.

**Disposition: accepted for the stated proof-only model, with no mathematical
blocker.** Two wording defects were corrected before acceptance: L now counts
vertices including the root, and compact-descriptor conversion is restricted
to geometry that actually has small output boundary support. The dense easy
and dense hard examples are explicitly proof-only.

The reviewed final mathematical draft has SHA-256
`2779ab0a5a836aa11add10f899eb0b4e3840de0cb41f6935231414a1dc942477`.
A later addition of a review-status link is administrative, not a new
theorem or execution. Any substantive later mathematical change needs its
own review delta.

## 1. Path factorization and native repair

For one observation row, set d_j=H_j-H_(j-1), with H_(-1)=0, and
q_j=sum_(i>=j)p_i. Finite telescoping gives

    sum_i H_i p_i
      =sum_i (sum_(j<=i)d_j)p_i
      =sum_j d_j (sum_(i>=j)p_i)
      =sum_j d_j q_j.

This is valid over the declared commutative ring, with no division. Changing
one H_j by delta adds delta to d_j and subtracts it from d_(j+1), when that
successor exists. No terminal boundary is missing: the suffix at the last
node already terminates at the last coefficient.

The original native insertion/deletion/relabel formulas preserve their
residuals and sums while changing one or two actual incidence cells. Applying
the derivative repair to those cells therefore closes the complete current
representation. Same-position repairs can cancel but do not accumulate
unresolved operations. Numeric H is not an existence or ownership index;
parity cancellation can leave distinct owned records alive.

The path accounting is correct: a point tag change and suffix query can use
a Fenwick tree with logarithmic work; the candidate's full query scans its
current boundary support and pays each sum lookup. The separate total-cache
alternative is explicitly charged. A noncyclic interval has at most two
boundaries and a wrapping interval at most three in this path basis.

## 2. Tree factorization and the four support costs

For a rooted tree, let T_vj indicate that v is an ancestor of j, including
v=j. Then z=Tp stores subtree sums. In a topological ordering T is triangular
with ones on its diagonal, so it is invertible over every unital ring.
Its inverse satisfies

    p_v=z_v-sum_(c child of v)z_c.

Consequently, if d=H T^-1, its entries are
d_v=H_v-H_parent(v), with the absent root parent equal to zero. Therefore
Hp=dz exactly. The key support statements follow from this one factorization:

* A point tag change at j updates exactly its ancestors' z entries.
* A point incidence change at j updates d_j and the d entries at j's children.
* An observation reads the current nonzero d row against z.
* Without a separate tag cache, the required p_j is reconstructed from its
  own z_j and its children's sums.

For a general supplied invertible T, these are respectively column support
of T, row support of T^-1, support of H T^-1, and the same inverse-row
support. This establishes the claimed common control of four operation
costs. It does not prove that an arbitrary useful sparse T exists or can
be discovered cheaply.

The selected binary-tree construction has incidence repair support at most
three and tag-sum update support at most L, where L counts vertices on the
longest root-to-node path. A relabel can change two incidence cells, hence
at most six derivative entries before overlaps/cancellations. The earlier
four-entry relabel bound applies to the path and is not the binary-tree
bound.

The selected implementation keeps an extra p array. Therefore a tag mutation
pays its tag-cache store in addition to the at-most-L subtree-sum stores.
Without that cache, z alone has a invertible coordinates, and raw tag access
takes at most three sum probes for a binary tree. The two arrays do not
represent 2a independent field values: one is a derived locality cache.
Neither representation compresses arbitrary live numeric values or native
payload identities below their actual information.

## 3. Exact height/degree limitation inside this family

A tree with maximum child count Delta and at most L vertices on any
root-to-node path has at most sum_(i=0)^(L-1) Delta^i nodes. Counting nodes
at each level proves this directly. For fixed Delta>=2, L must grow
logarithmically with the number of labels. For Delta=1 it is a path; a
star trades height two for a potentially linear root repair fanout.

Thus the paper's lower tradeoff is valid for these tree transforms with
explicit ancestor maintenance. It is not a lower bound for every dynamic
representation, a claim about actual coherence traffic, or a proof that
three affected derivative cells become three CPU instructions. The bounded
binary tree supplies one useful point on this restricted tradeoff.

## 4. Dense easy and dense hard: both rank implications fail

Over GF(2) with even a, H=J+I is invertible. If (J+I)y=0, then
y=(sum y_i)1, whose coordinate sum is zero because a is even, hence y=0.
Every H row is an all-one vector plus one coordinate impulse. The first
contributes only a root derivative; the impulse contributes its own node
and children. The resulting row support is at most Delta+2, hence at most
four in a binary tree. Full rank does not force large observation support
in this coordinate system.

For the converse, let every observation row be the same vector
v_j=depth(j) mod 2 on a tree with at least two nodes. This is a nonzero
rank-one H. Its root derivative is zero and every nonroot derivative is
one, so each selected tree decoder scans a-1 coefficients. A different
rank-one representation retaining the one value v p answers the same
fixed observations with one cache value and at most one cache update per
tag change. This is a concrete failure of the chosen tree despite low
rank, not a rejection of the low-rank route.

These are symbolic separating examples. They do not certify performance
of the new executable or create an automatic basis-selection policy.

## 5. Chart transport, conversion and discovery

The transport equations are correct:

    z'=T'T^-1z,
    d'=dT(T')^-1.

They preserve both p and H. No new raw numeric residual is needed merely
to write these identities, but materializing the new coefficients or
discovering a favorable chart can require many accesses and writes. The
document correctly refrains from calling arbitrary rebasing cheap.

For explicit fixed-reference exceptions E=H-J, processing each supplied
entry through its derivative plus the root reference term gives the stated
conversion. Its local fanout is two for the path, at most Delta+1 for a
general tree, plus map costs and final support. Dense old E still requires
reading dense input unless a separate verified description is supplied.

The descriptor qualification is essential. A single interval in heap label
order containing all nonleaf nodes of a complete binary tree has a root
boundary and a boundary at every leaf. Its descriptor is constant-size but
its tree derivative has Theta(a) entries. Therefore descriptor-length
construction applies to path intervals in the path basis or suitable supplied
tree-subtree/component boundaries, not arbitrary compact sets in any basis.
The final draft explicitly includes this counterexample and charges generated
support.

The raw unknown-matrix zero-discovery lower bound is valid: an unread zero
cell may instead be one without changing the entire observed transcript,
and invertibility ensures a different derivative. It only applies to that
raw-entry input model. Exact native cardinality, an existing current index,
maintained summaries or verified descriptors change the available information;
the draft explicitly allows these and does not impose an unnecessary scan
on a known empty map.

## 6. Scope accepted and what remains unproved

The accepted contribution is a current-incidence coordinate system closed
under declared native edits, with explicit query, tag-update, membership-
repair and optional tag-reconstruction support. The basic finite-difference,
ancestral-sum and Fenwick mechanisms are known tools and are not presented
as new inventions.

No code or timing result was verified here. The selected witness still needs
its independent native source/runtime audit and frozen execution evidence.
The theory gives no global coordinate optimizer, universal favorable
ordering, concurrent publication mechanism, stable borrowing across arbitrary
map edits, expiry discovery, or synchronous persistence protocol. Those
remaining obligations do not undermine the scoped algebra or local-repair
proof, but they must not be inferred from it.
