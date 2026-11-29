# C8 adversarial mathematical review: forest constraints and exact repair cost

Date: 2026-11-29. Same independent Nazo-State number-theory/algebra research track. This review derives the proposed C8 claims from their premises, examines counterexamples to stronger interpretations, and checks relevant older algorithmic precedents. It contains no implementation, timing run, Git mutation, or review of another contemporaneous research track. I implemented the earlier C1/C2 kernels; I have not implemented the C8 certificate, and this is a mathematical review rather than a claim of independent implementation validation.

## 1. Verdict

The core C8 proposal is correct when stated for a fixed, explicitly materialized binary vector, immutable previous equations, and a fixed external zero coordinate. The exact insertion repair cost is a component-size expression. Unrelated component flips cannot improve it because their supports are disjoint and their costs are positive.

The insertion-only weighted-union bound can be sharpened to

\[
W\le \frac M2\log_2 M+M
\]

changed logical coordinates, starting with M isolated variable vertices and an isolated ground. The additive M term accounts for grounding. For powers of two there is an adaptive prescribed-bit sequence attaining this expression, so the logarithmic total factor is not merely a loose analysis in this model. A fixed balanced edge order with independent fair prescribed bits gives half that lower bound in expectation.

Necessary qualifications are substantial: duplicate rows must be represented as parallel graph edges; the ground cannot be flipped; a consistent cycle is feasible but rank-dependent; the bound excludes deletion and old-value replacement; logical coordinates may be packed into fewer physical words; and arbitrary bit prescriptions are stronger than a restricted set of distinct physical-slot labels. Neither this lemma nor its lower bounds apply to all dictionaries, all representations, or generic native Rust V payloads.

A useful strengthening is that the exact component repair formula does **not** require the old graph to be a forest. It holds for every currently consistent row-weight-one/two system. The forest/full-row-rank premise guarantees representability of every right-hand side and makes the redundancy/component count exact.

## 2. State the model before the theorem

Let A be an n by M matrix over F2, with every row of weight one or two. Its columns correspond to M separately represented logical coordinates of z. The current state satisfies

\[
Az=v.
\]

Old A and old v remain fixed during an insertion. The insertion supplies one additional row a and prescribed bit b. An algorithm must produce an explicit z' with

\[
Az'=v,\qquad az'=b.
\]

Write u=z'+z and delta=b+az. The repair problem is exactly

\[
Au=0,\qquad au=\delta,
\]

and its cost is wt(u), the number of logical coordinates whose **final** contents differ. Any algorithm physically materializing z' must realize those changed coordinates. The count does not include row/key storage, component metadata, reads, repeated writes, allocation, or elapsed time.

Introduce vertex 0 with the fixed external value z_0=0; it is not one of the M stored variables. A row with support {j} is the edge {0,j}; a row with support {i,j} is the edge {i,j}. The graph is an undirected **multigraph**. Weight-two supports contain two different columns. A zero row is excluded; two references to the same column would cancel in F2 and must not be called a two-variable edge.

An edge is an equation, not merely an allowed placement. It has its corresponding prescribed bit in v. For a component C, define s(C) to be its number of stored variable vertices. For an ungrounded component, this is its ordinary vertex count and is at least one. The component G_0 containing vertex 0 has s(G_0) equal to its variable count; ground alone has size zero.

## 3. Independence, kernel, and the exact minimum

### 3.1 Independent rows are exactly a forest

If the graph contains a cycle, summing its incidence rows in F2 gives zero: each vertex is encountered an even number of times. This also holds after the ground column is omitted. Two identical rows give a parallel-edge cycle of length two. Forgetting edge multiplicity would therefore give a false independence criterion.

Conversely, suppose the graph is a forest. In every nontrivial tree there is a leaf different from vertex 0. Its variable column occurs in precisely one of that tree's rows. In a proposed row dependence, the coefficient of that row must vanish. Remove the edge and repeat. Every coefficient vanishes, so the rows are independent.

Thus a full-row-rank A corresponds to a forest with n edges on M+1 vertices. It has M+1-n components. Exactly one is grounded, so there are

\[
r=M-n
\]

ungrounded components. Their indicator vectors form a basis of ker A. This proves the dimension and component count constructively.

### 3.2 Kernel vectors are component-constant

Extend u by u_0=0. Each old edge equation in Au=0 says its endpoint bits are equal. Equality propagates along paths. Consequently u is constant on every connected component and is zero throughout the grounded component. Conversely, any choice of one bit per ungrounded component, extended by zero on the grounded component, satisfies every old edge equation.

This characterization is valid even when the graph has cycles. Cycles affect whether the original prescribed v is consistent and whether rows are independent, but do not change this homogeneous argument.

Let t_C be the chosen bit of an ungrounded component and set t_(G_0)=0. Because distinct components have disjoint supports,

\[
\operatorname{wt}(u)=\sum_{C\ne G_0}s(C)t_C.
\]

There are no hidden cancellations between these terms. Flipping a component twice cancels that flip and is equivalent to choosing t_C=0; it cannot reduce the final support below the minimum over the binary choices.

### 3.3 Append one edge

Let C and D be the old endpoint components of the appended row. The new correction constraint is

\[
t_C+t_D=\delta,
\]

with grounded t fixed to zero. This gives the complete case table:

| Old endpoint components | delta | Minimum changed coordinates | Rank effect |
|---|---:|---:|---|
| Any, same or different | 0 | 0 | Increases by one iff components differ |
| Same component | 1 | Infeasible | Row is dependent |
| Two distinct ungrounded components | 1 | min(s(C),s(D)) | Increases by one |
| One grounded, one ungrounded component C | 1 | s(C) | Increases by one |

For two ungrounded endpoints and delta=1, exactly one endpoint component must flip. Other components do not appear in the new equation. Flipping any of them adds a positive disjoint support and cannot improve the minimum. For a grounded endpoint, the ungrounded component must flip; comparing its size with the grounded component's size would be an error. In particular, ground alone has zero stored size but cannot be selected as a free zero-cost repair.

If the endpoints were already connected, every old solution induces the same endpoint difference. A delta=0 append is feasible and changes no z coordinate, but the appended row is dependent. Therefore an implementation maintaining a *full-row-rank list of all constraints* must reject or separately classify it as redundant; it cannot count it as a newly independent row. A delta=1 append is inconsistent with the old equations.

The minimum formula is constructive: find endpoint components and sizes, compute delta, and enumerate precisely the selected component when a flip is required. The cost of finding and enumerating components is a separate algorithmic obligation, not an implication of the algebra alone.

## 4. Linear repairs with redundancy, including sharp rank-sensitive bounds

### 4.1 Balanced witness with positive redundancy before and after

For M=2k, partition all variable vertices into two ungrounded trees with k vertices each; keep ground isolated. There are n=2k-2=M-2 independent rows, hence r=2. Append an edge joining the trees and choose its prescribed bit so delta=1. Every valid repair changes k=M/2 variables. After the append, rank increases by one and r becomes one: positive redundancy remains.

A small witness is

\[
A=\begin{pmatrix}1&1&0&0\\0&0&1&1\end{pmatrix},\quad
z=0,\quad v=0,\quad
a=(0,1,1,0),\quad b=1.
\]

The only relevant correction choices are (1,1,0,0) and (0,0,1,1), each of weight two. The empty correction and flipping both components give the wrong appended parity. For odd M, use balanced floor/ceiling sizes and obtain floor(M/2).

This is a worst-case prescribed-input statement relative to the current explicit z. If the next prescribed b is known before constructing z, an offline constructor may orient the old components to make delta zero. The online lower bound must not silently assume such foreknowledge is unavailable while presenting an offline workload.

### 4.2 Even proportional redundancy does not ensure local repair

Let r=M-n>=2. Use two ungrounded trees whose combined size is n+2, as balanced as possible, together with r-2 isolated free vertices and an isolated ground. The trees contain exactly n edges. Appending their bridge with delta=1 costs

\[
\left\lfloor\frac{n+2}{2}\right\rfloor.
\]

Thus, whenever n is a fixed positive fraction of M, the repair is Omega(M), even if r is also a fixed positive fraction of M. The extra isolated components cannot help repair the particular appended edge. This refutes the broad inference “some/proportional nullspace freedom guarantees local insertion repair.” It does not refute a placement algorithm that proves it can always select a different permitted row involving a small component.

### 4.3 Sharp upper bounds from n and the grounded size

Let g=s(G_0). The r ungrounded components partition M-g variable vertices. Each has at least one vertex. For a forced grounded/free merge, the free component can have at most

\[
M-g-(r-1)=n-g+1
\]

variables. This is attained by putting all other free components at size one. For a free/free merge with r>=2, their combined size is at most

\[
M-g-(r-2)=n-g+2,
\]

so the smaller one has size at most floor((n-g+2)/2). Balanced endpoint components with all others isolated attain this bound.

These are exact worst-case bounds in terms of the current rank and grounded size, not merely asymptotic examples. With an isolated ground and one free tree of n+1 vertices, a new singleton row to ground can force n+1 changes. If singleton rows are excluded from a later model, that particular grounded witness is unavailable, but the all-weight-two bridge witness survives.

## 5. Insertion-only union by size: a sharp total bound

### 5.1 Algorithm and scope

Start with M isolated variable vertices and an isolated ground. Append independent rows only, and never change earlier prescribed bits. For delta=1 between two ungrounded components, flip a smaller component. For delta=1 involving ground, flip the ungrounded component. For delta=0, perform no z flip, although connectivity metadata must still be merged.

This is an append-only theorem. It excludes old-value replacement, deletion, rehashing, remapping physical coordinates, and hidden deferred offsets. It bounds actual changed coordinates of z; it does not by itself bound all metadata work or a complete dictionary operation.

### 5.2 Clean telescoping potential, including ground

Use **all** components in the potential and count stored variables only:

\[
\Phi=\sum_C f(s(C)),\qquad f(s)=s\log_2 s,\quad f(0)=0.
\]

Initially Phi=0. Component sizes sum to M, so at all times Phi<=M log2 M. This includes the grounded component. A potential over free components alone would drop when a component becomes grounded and requires extra bookkeeping; it must not be telescoped as if it were monotone.

For a free/free merge with sizes 1<=a<=b,

\[
\Delta\Phi=f(a+b)-f(a)-f(b)\ge2a.
\]

One elementary proof sets t=b/a>=1. The ratio DeltaPhi/a is `(1+t)log2(1+t)-t log2(t)`, which equals two at t=1 and has derivative log2(1+1/t)>0. Thus the actual flip cost, either zero or a, is at most DeltaPhi/2.

A grounded/free merge also has DeltaPhi>=0, including the ground-alone size-zero case. Hence all free/free flip costs telescope to at most M log2 M/2.

Every variable can join the grounded component only once. Once grounded, a homogeneous repair preserving all old equations must leave it unchanged. Therefore grounding flips contribute at most M in total. Combining the charges gives

\[
W\le\frac M2\log_2 M+M.
\]

From an already constructed forest with initial potential Phi_0 and g_0 grounded variables, the same argument gives the useful bound

\[
W_{\rm future}\le\frac{M\log_2 M-\Phi_0}{2}+(M-g_0).
\]

Do not divide this future bound by a small number of remaining merges and announce O(log M) amortized cost from an arbitrary loaded starting state. A single remaining merge may still be linear. The familiar O(log M) amortized statement concerns the whole construction history from isolated vertices, with O(M) successful merges.

### 5.3 Tight balanced sequence and expected lower bound

Let M=2^h. Pair singleton components, then pair size-two components, and continue in balanced levels. Use a fixed endpoint edge between each paired pair of trees. At each level there are M/2^j merges of components of size 2^(j-1), so forcing delta=1 costs M/2 per level. After h levels the cost is

\[
\frac M2\log_2 M.
\]

Finally append a singleton row grounding the entire M-variable component, again with delta=1; this costs M. The total exactly attains the upper-bound expression for the specified minimum-repair algorithm.

For a stronger adversarial reading, an online adversary observes the current explicit z and chooses each new b opposite to the currently induced endpoint parity. Every algorithm preserving the same old matrix and explicit state must then pay at least the component minimum at each step, regardless of extra proactive component flips. Such extra flips cannot shrink the graph components, and the next prescribed bit is chosen from the actual state.

An adaptive prescribed-bit adversary is not needed for an expected lower bound. Fix the balanced edge order, choose each new b independently and uniformly, and require online answers. Conditional on the entire past and the algorithm's current random state, delta is a fair bit. The expected necessary cost is therefore at least

\[
\frac M4\log_2 M+\frac M2.
\]

This expectation is over prescribed bits on a fixed structured edge sequence, not a theorem about a particular randomized key hash or a real workload. It still establishes that a general linear-total repair bound is unavailable in this explicit two-coordinate model.

### 5.4 Why deletion and overwrites are separate

Retain two balanced trees and repeatedly append their bridge, delete it, and append it with the opposite required bit. The two prescribed bridge states are separated by a correction of at least the smaller component's size. Charging work over each delete/reinsert cycle gives linear cost per cycle; moving the flip into deletion does not remove it. Thus the global O(M log M) construction bound does not survive arbitrary churn.

Replacing an existing row's prescribed value also lies outside the immutable-old-equation premise. In an engine where the code stores only slot labels, replacing the native V may leave the label unchanged and avoid this problem. That is an important semantic distinction to state explicitly; payload coding and locator coding are different experiments.

## 6. Loopholes which change the model rather than refute the lemma

### 6.1 Packed cells and physical writes

wt(u) counts logical coordinates. If M binary coordinates are packed into ceil(M/w) machine words, a whole-component correction can change many bits with one word operation when the mask is available. A lower bound of Omega(M) changed bits is not an Omega(M) machine-store or time bound. For a tiny page, every encoded label bit may fit in one or a few machine words.

If each coordinate is a separate word containing a multi-bit XOR label, a nonzero component delta changes every word of that component, so the same coordinate-support result applies to changed words. Vectorization may still alter instruction counts. Packing, mask construction, component layout, and cache-line sharing must be included before translating the certificate into a hardware cost claim.

### 6.2 Lazy offsets, indirection, and row changes

A representation may retain relative component offsets in a union forest instead of eagerly changing every coordinate. Such a representation can escape the explicit-z write bound, but a query then has to recover the relevant offsets or traversals. It is no longer the stipulated two direct coordinate accesses. A single shared offset on the already merged component cancels on both endpoints and cannot by itself repair a new edge; relative information about the formerly separate sides must remain somewhere.

Similarly, choosing a different row for the arriving key, changing old rows or seeds, swapping the meanings of physical coordinates, stashing a constraint, batching future constraints, or reconstructing offline changes the optimization problem. These may be legitimate next candidates, but their metadata, queries and repairs must be costed. The C8 formula cannot be used as a universal lower bound against them.

### 6.3 Full row rank versus restricted distinct labels

Full row rank is equivalent to solvability for **every** binary right-hand side. A slot-label locator only needs right-hand sides coming from allowed distinct nonzero labels. Dependent constraints can still be consistent for such a restricted family.

For example, a triangle gives three dependent rows whose XOR is zero. The distinct two-bit labels 01, 10 and 11 also XOR to zero, so all three labels are simultaneously representable. Hence rank deficiency alone does not prove that a particular exact-slot assignment is impossible. Conversely, it does not prove that all future permitted assignments will remain consistent.

The balanced lower-bound constructions choose arbitrary prescribed bits or words. They must not be claimed as lower bounds for distinct slot-label insertions without showing that the adversarial prescribed label is legal and available in that physical state. When only one free slot label remains, the algorithm may not have freedom to choose or adversarially prescribe both parities. The local min-repair formula still applies to the actual discrepancy; the global hard-sequence argument needs a separate embedding.

### 6.4 Arbitrary V and exact-key membership

Generic native V is not a vector of XOR-able field values. XOR-coding object representations would not preserve ownership, initialization, pointer validity, destructors or Zero-Copy semantics. A compatible route is to encode small routing labels, while retaining full keys and V in stable native slots.

Then a retrieval result is only a candidate label. Exact misses, duplicate keys, colliding query rows, removal, full capacity and native borrowing still require a correct full-key/occupancy protocol. Finding a row or edge by first performing the original dictionary lookup is circular as a claimed speed improvement. All key-to-endpoint computation and collision handling must be supplied and charged.

## 7. Prior art and originality boundary

[Dietzfelbinger and Pagh, *Succinct Data Structures for Retrieval and Approximate Membership*, arXiv:0803.3693](https://arxiv.org/pdf/0803.3693), explicitly uses sparse binary linear systems, full-row-rank constructions and XOR combinations for retrieval. Its model permits arbitrary answers outside the stored set and is static. Its introduction credits earlier graph/XOR retrieval and perfect-hashing work. This is direct prior art for the algebraic representation family; it does not by itself prove this C8 dynamic repair bound.

The current arXiv PDF reports v1, 26 March 2008 in its header, while the internal title-page date is 1 November 2018. This review uses the stable identifier and inspected content rather than treating that internal date as a new discovery date. An author-hosted mirror was inaccessible in this pass; the arXiv PDF was readable.

[Stajano and Sauerwald's Cambridge algorithms notes, Lent 2015](https://www.cl.cam.ac.uk/teaching/1415/Algorithms/disjointsets.pdf), explicitly describe weighted union, the size-doubling proof, O(m+n log n) total pointer-update cost, and possible linear individual operations. These are instructor-authored teaching notes establishing that the merge accounting is standard, not a priority claim about the original invention of union-find.

C8 combines standard incidence/forest algebra with explicit minimum-support repair accounting and a grounded-component case. Its exact scope and counterexamples may be valuable for this research, but neither the underlying XOR representation nor the weighted-union amortization is novel. This bounded review does not certify priority for the particular theorem statement or the sharper constant. A new storage contribution would require a useful dynamic row-selection/repair/space theorem or a convincing implementation advantage under complete exact semantics, not a new name for these ingredients.

## 8. Suggested certificate obligations for the implementing reviewer

These are mathematical test obligations, not claims that this review executed them:

1. Enumerate small binary row-weight-one/two systems, preserving duplicate rows. Compare Gaussian rank against multigraph forest status.
2. For every tested consistent state and appended row, enumerate all u and directly check `Au=0` and `au=delta`; compare the minimum support with the component formula. Include cycles for the generalized consistent-system lemma.
3. Include isolated ground, large grounded component, two free components, repeated rows, zero-row rejection, delta zero, and both possible discrepancy bits.
4. Check redundancy counts, the rank-sensitive bounds `n-g+1` and `floor((n-g+2)/2)`, and balanced witnesses with additional isolated components.
5. For insertion-only traces, record both free/free and grounding changes. Verify the all-component potential and the power-of-two equality sequence. Do not count zero-discrepancy merges as zero total operation cost.
6. Keep the packed-cell and restricted-label counterexamples outside the theorem's purported lower-bound scope; if a later candidate uses them, test that new model separately.

No Rust, Lean or Isabelle execution and no performance run was performed for this document. The review finds no defect in the scoped minimum-repair claim; it rejects stronger claims of universal dynamic-dictionary lower bounds, constant update cost from redundancy alone, or hardware speed determined by logical sparsity.

## 9. Static review of the subsequently supplied finite certificate

After completing the mathematical review, the implementing reviewer supplied `sparse_repair_check.rs`, its JSON and execution manifest. I read the 513-line source without compiling or executing it. The inspected source SHA-256 is `187e4deab9d124be994a2ec8e69715080b257fd0a12b2f267fd3054e535dda26`; the raw JSON SHA-256 is `d9436b672aa5bcb66b17b4af9edfde3172f0a017da3ad47420b51e917bd0ccb9`. These agree with the provided manifest. Reported execution success remains the implementing reviewer's execution, not mine.

No blocking logic or circularity defect was found in the stated independent-old-system coverage. The rank calculation uses rectangular Gaussian elimination without graph data. For each retained independent old row set, the brute path visits every vector in F2^M and filters it solely by dot products with the old rows. It then considers every vector of that exact kernel for each appended row and both discrepancies. The graph path separately traverses endpoint adjacency and applies the proposed component rule. Comparing minimum weights rather than witness identity correctly permits different tied optima; the selected graph witness is also checked directly against old and new algebraic constraints.

The row-set enumeration visits all distinct weight-one/two rows in combinations of sizes zero through M for M=1..6, and checks the enumerated combination counts. Quotienting old row permutations is legitimate because simultaneous row/right-hand-side permutation does not alter this homogeneous correction problem. Independent old matrices cannot contain duplicate rows; appending an already present row is still included, so the relevant parallel-edge dependent append is covered.

Precise limits should remain visible. Old rank-deficient row sets are discarded before the graph/brute repair comparison, so this certificate does not exhaustively check the generalized consistent-cyclic-old-system lemma in §3.2. It also does not directly test the forest/rank equivalence on those discarded old sets. Zero rows are outside its nonzero-support input model. The balanced sequences up to M=64 use the graph rule to construct repairs and then verify every retained equation, rank increment and stated total; they do not brute-force all 2^64 vectors. Their targets are intentionally selected from the current state to force discrepancy one. The general potential upper bound and global minimum lower bound therefore remain mathematical arguments, not conclusions of exhaustive large-state execution.

The manifest reports 40,231 independent old sets, 823,322 appended candidates and 1,646,644 discrepancy cases, with 16 fixtures and 127 operations in the power-of-two sequences. I inspected how these counters and coverage checks are produced; I did not independently rerun the checker or certify machine-level performance from them. No source change or additional run is requested by this static review.
