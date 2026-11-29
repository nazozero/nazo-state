# C8: exact repair cost when a two-probe binary encoding gains a row

Date: 2026-11-29. Status: proved within the explicit model below and checked by exhaustive finite Rust enumeration. This is a model discriminator and a known-technique control, not a new dictionary or a measured engine improvement. Novelty is not established. No Lean/Isabelle formal theorem or external peer review is claimed.

## 1. Question and result

C7 separated cheap updates of existing values from a claim about independently coded blocks. Its rectangular stored-center star already showed that redundancy changes the square-matrix result. C8 asks a different question: after a new equation arrives, how many already allocated storage coordinates must change while every old value remains equal to its previous value?

For binary rows with one or two nonzero entries, the exact answer is determined by connected components. If the new row joins two ungrounded components of sizes `a` and `b`, a nonzero residual costs exactly `min(a,b)` changed coordinates. If it joins an ungrounded component to fixed ground, the cost is the entire ungrounded component. A row inside an existing component is inconsistent for residual one and redundant for residual zero.

Consequently, spare cells alone do not imply cheap insertion. Two balanced free components require `M/2` changed coordinates when connected by an inconsistent-with-current-state new equation, even though one degree of freedom remains after insertion. A single free component attached to ground requires all `M` coordinates to change. In an insert-only execution using minimum-component repair, the total is at most

\[
W \le \frac{M}{2}\log_2 M+M.
\]

The bound is attained for powers of two by balanced free-component merges with residual one followed by one grounding operation. This total counts changes of explicit mathematical coordinates, not machine instructions, cache-line writes, or transaction commits.

## 2. Exact model and accounting

There are `M` fixed, labelled storage coordinates

\[
z=(z_1,\ldots,z_M)\in\mathbb F_2^M.
\]

Old logical values are `v=Az`, where `A` is an `n×M` binary matrix with independent nonzero rows, each of Hamming weight at most two. Let `r=M−n` denote redundancy. Coordinate zero is an external fixed zero, not an additional stored cell.

Appending a nonzero row `a` of weight at most two and a prescribed new bit `b` requires a new stored vector `z+u` satisfying

\[
A(z+u)=Az,
\qquad a(z+u)=b.
\]

With residual `δ=b+az`, these conditions are exactly

\[
Au=0,\qquad au=\delta.
\tag{1}
\]

The repair cost is `wt(u)`: how many explicit coordinates change. Existing rows, their right-hand sides, the coordinates, and the row-to-coordinate mapping are fixed during repair. No auxiliary value offsets, deferred updates, logged alternative values, or pointer remapping may change the interpretation of `z`. Structural graph bookkeeping is allowed only when charged separately; it does not evade (1).

The initial state has already been materialized when the new target is supplied. An offline algorithm that knows all future equations can select a different initial state; this is a different construction problem. The worst-case target for a given current state is always available: choose `b=az+1`. No probabilistic hash assumption is used in the theorem.

The theorem is about insertion preserving all existing values. Updating one existing value instead solves `Au=δe_i`; deleting a row changes the feasible repair subspace. Neither operation is interchangeable with (1).

## 3. Incidence representation, rank, and nullspace

In the independent old systems the rows are distinct. When discussing the
generalization to dependent rows, retain one edge per row and regard the graph
as a multigraph: equal rows are parallel edges. Do not collapse repeated rows
when reasoning from the edge count to independence.

Construct a graph on vertices `{0,1,…,M}`. A row `e_j` becomes edge `{0,j}`. A row `e_j+e_k` becomes edge `{j,k}`. Every allowed row corresponds to one edge of the complete simple graph on these vertices.

### Lemma 1: component nullspace

Let the graph have `c` connected components, one containing ground zero. A vector `u` satisfies `Au=0` exactly when its entries are constant on every component, with constant zero on the grounded component.

**Proof.** A two-entry row says `u_j+u_k=0`, so its endpoints have equal values. A one-entry row says `u_j=0`, equivalent to equality with fixed `u_0=0`. Equality propagates along every path. Conversely, such component-constant assignments satisfy every row. Each ungrounded component has one freely chosen bit. Thus

\[
\dim\ker A=c-1,
\qquad\operatorname{rank}A=M-c+1.
\tag{2}
\]

No elimination or hash assumption is hidden in this argument.

### Corollary: independent rows form a forest

When the `n` rows are independent, (2) gives `c=M+1−n=r+1`. The graph has `M+1` vertices and `n` edges, so it has exactly `vertices−components` edges and is a forest. Equivalently, a cycle sums to the zero row over `F2`; a forest has no such dependence.

The nullspace lemma itself also applies to a currently consistent graph with cycles. Independence is needed to accept arbitrary old right-hand sides and to identify `r` with the number of free components. We use independent rows in the exhaustive checker so the old representation can encode every old value vector.

## 4. Exact insertion theorem

For a component `C`, write `s(C)` for its number of stored vertices. Ground itself contributes zero to size. Let endpoints of the appended edge lie in components `C_i,C_j`. The grounded component cannot be flipped even if its number of stored vertices is smaller than another component.

For any residual zero, `u=0` is feasible and has minimum cost zero. For residual one:

| Appended endpoints | Rank change | Feasibility and exact minimum changes |
|---|---:|---|
| Same old component | 0 | Infeasible |
| Two different ungrounded components | +1 | `min(s(C_i),s(C_j))` |
| Grounded component and a different component `C` | +1 | `s(C)` |

**Proof.** By Lemma 1, a feasible old-value-preserving repair is specified by one constant `t_C∈F2` for each ungrounded component, with `t_ground=0`. If both endpoints belong to one component, their contributions cancel, so `au=0` for every admissible repair. Residual one is therefore impossible.

For distinct ungrounded components, the appended equation is `t_i+t_j=1`, forcing exactly one of these two constants to be one. Changing any unrelated component only adds cost. Choosing the smaller endpoint component gives a feasible repair, while every feasible repair must pay for at least one entire endpoint component. This proves both the upper and lower bounds.

If one endpoint component is grounded, its constant is fixed at zero. Every coordinate of the other component must change. Other component constants can be zero. Finally, joining two components decreases `c` by one, so (2) makes the new rank larger by one. Adding an edge inside a component leaves `c`, hence rank, unchanged. ∎

An explicit minimum repair is therefore available without Gaussian elimination once component membership and member iteration are available. Test the endpoints' components, choose the permitted component of minimum size, and toggle every variable in it. This is the familiar component-offset assignment method, with offsets materialized in all affected cells.

### Extension to word-sized XOR symbols

The same proof works for `z_j∈F2^w`, with a single word-sized nonzero residual `δ`. Each component has a constant vector. For a free/free bridge, at least one endpoint component has a nonzero vector; assigning `δ` to the smaller component and zero elsewhere attains the same coordinate count. Assigning nonzero vectors to both endpoints cannot improve the count. This assumes each symbol is a separately charged coordinate; packing many binary coordinates into one physical word changes the machine-store model.

## 5. Counterexamples to a cheap-insertion interpretation

### 5.1 Balanced free components with redundancy remaining

Set `M=2k`. Leave ground isolated. Form one path on vertices `1,…,k` and another on `k+1,…,2k`. There are `n=M−2` independent old rows, so redundancy is **two before insertion**. Choose old state zero and all old values zero. Append edge `{1,k+1}` with target one.

The two endpoint components each contain `k` variables. Any solution must flip all variables in one path. Exact cost is `k=M/2`. The resulting matrix has `M−1` independent rows and redundancy **one after insertion**.

This is not a counterexample only at zero redundancy. For `M=2k+s`, add `s` isolated variable vertices. Redundancy before insertion becomes `s+2`, while the selected bridge still costs `k=(M−r+2)/2`. Other unused freedoms cannot repair that particular equation because its endpoints do not read those coordinates.

### 5.2 One spare degree of freedom, followed by grounding

Put all `M` variable vertices in a path and leave ground isolated. There are `M−1` independent old rows. Append singleton row `e_1` with residual one. The old nullspace consists of only the all-zero and all-one vectors, so all `M` coordinates must change. The external fixed ground is not a spare coordinate that can be toggled.

### 5.3 Stored-center star: cheap old point updates, expensive new equation

Use stored vertex `1` as the center and old rows `e_1+e_j`, `j=2,…,M`. Updating old row `j` alone can be done by toggling leaf `j`: one changed coordinate with two query probes. This is the rectangular-star counterexample relevant to C7.

However, appending the new singleton row `e_1` with residual one requires flipping the center and every leaf. The star is one ungrounded component. A row joining two vertices already inside that star cannot encode an arbitrary independent new bit at all: residual one is inconsistent. A sparse right inverse for existing outputs does not supply a sparse repair in the old nullspace for every new equation.

### 5.4 Cycle closure distinguishes consistency from capacity

With old edges `{1,2}` and `{2,3}`, append `{1,3}`. Its row is the XOR of the old rows. Target equal to the implied value is accepted with zero changes, but rank does not increase. The other target is impossible. Counting a zero-repair dependent append as storage capacity for one arbitrary new value would be incorrect.

### 5.5 Sharp bounds given rank and grounded size

Let `g` be the number of stored variables in the grounded component. The `r=M−n` free components partition `M−g` variables. If `r≥1`, a selected free component has size at most `M−g−(r−1)=n−g+1`; placing all other free components at size one attains this bound. Thus a grounded append can force exactly `n−g+1` changes in the worst case with these parameters. If `r≥2`, two selected free components have combined size at most `n−g+2`; balancing them gives the sharp free/free maximum `floor((n−g+2)/2)`. These bounds concern the chosen row and currently independent forest. They do not prevent a placement algorithm from selecting another permitted row involving a smaller component.

## 6. Insert-only total: tight weighted-merging bound

Start with `M` singleton variable components and isolated fixed ground. Consider at most `M` independent row insertions, preserving every old right-hand side. On a residual-one free/free merge, flip the smaller component. On a residual-one merge involving ground, flip the ungrounded component. A zero residual requires no value changes, although component metadata still changes.

Define a potential over **all** components, including the grounded component:

\[
\Phi=\sum_C s(C)\log_2s(C),\qquad 0\log_2 0=0.
\tag{3}
\]

Sizes count stored coordinates only. Initially `Φ=0`; always `Φ≤M log2 M`. Merging components of sizes `a,b` changes the potential by

\[
D(a,b)=(a+b)\log_2(a+b)-a\log_2a-b\log_2b\ge0.
\]

For a free/free merge `a,b≥1`, and

\[
D(a,b)\ge2\min(a,b).
\tag{4}
\]

To verify (4), assume `a≤b` and put `t=b/a≥1`. Dividing by `a` leaves `(1+t)log2(1+t)−t log2t`, whose value at one is two and whose derivative is `log2(1+1/t)>0`. Equality holds exactly when `a=b`.

Each free/free repair costs either zero or `min(a,b)`, so its cost is at most half its potential increase. Grounded merges also have nonnegative potential increases; thus summing only the free/free contributions gives

\[
W_{\rm free/free}\le\tfrac12(\Phi_{\rm final}-\Phi_{\rm initial})
\le\frac M2\log_2M.
\]

For merges involving ground, every variable can belong to the newly grounded side at most once. Once grounded, it lies in a component whose repair constant must remain zero forever in this insert-only execution. Hence `W_ground≤M`, proving the announced total bound. Including the grounded component in (3) is essential: removing it from the potential would allow potential to disappear at a grounding operation and invalidate this telescoping argument.

### Tight construction and random targets

For `M=2^h`, merge equal-sized free components at each of `h` levels. Each level costs exactly `M/2` when all residuals are one. Then connect the final free component to ground with residual one, costing `M`. Prescribe each arriving bit as the current decoded bit XOR one. The resulting online execution attains

\[
W=\frac M2\log_2M+M.
\]

This describes a target sequence that forces discrepancies after the current state has been chosen. It is not a claim that every value sequence costs that much. For independent fair target bits and the same fixed balanced edge order, each conditional residual is fair, so expected coordinate changes under this repair rule are half the displayed worst-case total. No random experiment is needed for that conditional expectation.

The bound is a weighted-merging amortization, not a new asymptotic technique. It does not imply a small worst-case insertion: the final grounding still costs `M`.

### Deletion and relinking invalidate the monotone total

Delete the bridge from the balanced example and later reinsert it with the opposite decoded value. The graph again contains the same two large components before insertion, and another `M/2` changes are necessary. Repeat indefinitely. The fact that each variable grounds or moves into a larger component only a bounded number of times no longer applies once components may split. A fully dynamic bound needs another argument and cannot inherit (3) unchanged.

## 7. Computational and state-store meaning

### Metadata and materialization

Given an explicit row, computing the residual takes at most two coordinate reads. Finding component IDs and iterating a chosen component are additional operations. A union structure plus component member lists uses `O(M)` structural words; it can enumerate the changed coordinates and splice lists. Alternatively, flat owner IDs plus member lists and small-to-large relabelling give an `O(M log M)` total metadata-update bound. Grounded attachments are charged separately once per variable. All these words count in memory comparisons, and their writes are not included in the exact minimum `wt(u)`.

If component information is reconstructed from the graph on every insertion, the same algebraic minimum remains valid, but discovering the repair can require `O(M)` work per step. A bound on changed value coordinates is not automatically a bound on execution time.

For a completely known forest and all values known in advance, one root choice and a traversal assign the vertex values in linear work. This is already classical static construction. The `O(M log M)` repair argument is useful only to describe incremental preservation of previously materialized values; it should not replace a linear offline constructor without a workload reason.

### Arbitrary keys, exact lookup, and native payloads

Nothing above maps an arbitrary key to its row. An actual dictionary must implement that map, detect duplicates and conflicts, establish row independence, and define what happens when candidate endpoints lie in the same component. Rehashing, alternate choices, extra cells, and key-to-row metadata all cost resources. Assuming that the desired row is already known would hide much of the dictionary problem. At `n=M`, no further independent row can be appended with these fixed cells.

Sparse retrieval papers permit arbitrary outputs on absent keys; an exact dictionary must preserve full-key verification or another exact membership mechanism. Encoding a slot label can preserve an arbitrary owned payload outside the linear array, but then the slot array, exact keys, bounds checks, ownership, free-slot management, and extra payload read remain part of the algorithm. XORing the object representation of a general Rust `V` is neither an algebraic operation on `V` nor a sound ownership strategy. No such operation is proposed here.

The arbitrary-value premise must also survive any proposed slot-label adaptation. Full row rank is equivalent to representing every right-hand side; a locator may need only a restricted family of distinct nonzero labels. A triangle's three dependent rows can, for example, carry distinct two-bit labels `01`, `10`, and `11`, whose XOR is zero. The local repair formula still applies to its actual residual, but a global adversarial insertion sequence must separately show that each prescribed label is a legal available slot. The arbitrary-bit lower-bound sequence does not establish that fact for a bounded page locator.

Direct indexed storage remains a stronger control for already-known row IDs: one native-value read and one point update suffice without coding. A useful coded index would need to demonstrate some other benefit after the key-to-row and membership costs are included.

### Isolation and persistence are outside this certificate

Equation (1) guarantees old values before and after the complete repair. During an ordinary sequence of individual cell writes, an old edge can briefly have only one endpoint changed and therefore decode an incorrect old value. The proof supplies no concurrent snapshot, transaction atomicity, or durability protocol. Locks, versions, copying, or a log would require an explicit additional design and a fair cost model. The checker is a sequential mathematical program; it makes no equivalent-engine-semantic comparison.

## 8. Primary-source audit and novelty classification

The following original technical sources were inspected. They establish that graph-based vertex assignment, sparse linear retrieval, and weighted union are substantial prior art. The exact model-specific cost formula above was derived and checked here; no claim is made that it is absent from prior literature.

| Source | Inspected content and relevance | Limits of what was verified |
|---|---|---|
| Z. J. Czech, G. Havas, B. S. Majewski, **An optimal algorithm for generating minimal perfect hash functions**, *Information Processing Letters* 43 (1992), 257–264, published 1992-10-05. [Author-hosted original PDF](https://staff.itee.uq.edu.au/havas/1992chm.pdf). | Section 2 maps keys to graph edges, prescribes edge labels, and assigns endpoint values by traversing an acyclic graph. Section 3 distinguishes graph generation from assignment. The operation is addition modulo the output range, so it is related prior art rather than literally this binary incremental repair algorithm. | Static construction. Random graph generation and its assumptions must be charged. It does not establish constant-size repair for arbitrary online appended edges. |
| M. Dietzfelbinger, R. Pagh, **Succinct Data Structures for Retrieval and Approximate Membership**, [arXiv:0803.3693v1 original PDF](https://arxiv.org/pdf/0803.3693). | Section 1.1 explicitly separates retrieval from exact dictionaries. Section 2.1 Remark 1 connects weight-two incidence rows to graph acyclicity. Section 2.2 constructs sparse binary equations and discusses rank, restarts, and a right-inverse solution. | Static data and specified random-hash assumptions. Arbitrary outputs on absent keys. The PDF carries the arXiv v1 header dated 2008-03-26 and an internal manuscript date of 2018-11-01; both are recorded rather than silently treating the internal date as a new result. No threshold numeral is needed for C8. |
| R. E. Tarjan, **Efficiency of a Good But Not Linear Set Union Algorithm**, *Journal of the ACM* 22(2), April 1975, 215–225. [Original paper PDF mirror](https://deltadbu.github.io/UCAS_algorithm_course/Lectures/Union-Find-Tarjan1975.pdf). | Introduction states the weighted union rule, the needed size metadata, and classical set-union analysis. This supports classifying small-to-large bookkeeping as an established method. | Its operations and bounds concern a union-find representation, not automatically the value-cell repair cost or transaction semantics of C8. The proof of (3)–(4) is provided explicitly rather than importing a mismatched runtime bound. |
| M. J. Fischer, **Efficiency of Equivalence Algorithms**, MIT AIM-256, issued 1972-04-01. [Institutional record](https://dspace.mit.edu/entities/publication/c1b40485-8313-43cb-9743-9e674348a810). | Institutional metadata and author abstract identify equivalence-class maintenance and Galler–Fischer antecedents. | Full PDF requests returned HTTP 429, so its complete proof was not audited. The 1964 Galler–Fischer DOI PDF returned HTTP 403. Neither inaccessible text is claimed as read; Tarjan's accessible original paper supplies the weighted-union evidence used here. |

All source accesses above occurred on 2026-11-29. No news report, theorem name alone, or analogy with BSD/Hodge was used to justify this construction. This route arose because explicit linear constraints expose a computationally testable repair obstruction. It is classified as a useful negative boundary and known-method control, with novelty unestablished.

## 9. Executable finite certificate

The artifacts were originally executed outside the engine source tree. They
are now preserved in this research directory without changing source or raw
output content. The manifest retains the original execution paths as historical
provenance. Repository locations are:

| Original artifact | Preserved file |
|---|---|
| `sparse_repair_check.rs` | [review/sparse_repair_check.rs](review/sparse_repair_check.rs) |
| `sparse_repair_check.json` | [results/sparse-repair.json](results/sparse-repair.json) |
| `sparse_repair_check_manifest.json` | [review/sparse-repair-manifest.json](review/sparse-repair-manifest.json) |
| `sparse_repair_rustc.txt` | [review/sparse-repair-rustc.txt](review/sparse-repair-rustc.txt) |
| `c8_adversarial_review.md` | [review/sparse-repair-review.md](review/sparse-repair-review.md) |

Reproduce from the repository root without overwriting original evidence:

```sh
rustc +1.100.0 --edition=2024 -C opt-level=1 -D warnings research/number-theory-algebra/review/sparse_repair_check.rs -o /tmp/nazo-sparse-repair-check
/tmp/nazo-sparse-repair-check > /tmp/nazo-sparse-repair-check.json
diff -u research/number-theory-algebra/results/sparse-repair.json /tmp/nazo-sparse-repair-check.json
```

Original artifact descriptions:

- `sparse_repair_check.rs`: complete safe Rust source, `#![forbid(unsafe_code)]`, no dependencies.
- `sparse_repair_check.json`: unedited program stdout containing all aggregate counts, per-rank counts, cost histograms, first witnesses for every attainable positive cost, 16 explicit fixtures, and every operation of the tight insertion sequences.
- `sparse_repair_check_manifest.json`: toolchain, build command, source/binary/output hashes, coverage, and limitations.
- `sparse_repair_rustc.txt`: the actual `rustc -Vv` output.

Compiler: `rustc 1.100.0 (0ef1bc386 2026-11-09)`, commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, host `x86_64-unknown-linux-gnu`, LLVM `23.1.5`. Edition is 2024.

```text
/home/agent/.cargo/bin/rustc +1.100.0 --edition=2024 -C opt-level=1 -D warnings sparse_repair_check.rs -o sparse_repair_check
./sparse_repair_check > sparse_repair_check.json
```

Build and execution both exited zero on the first run. No benchmark or timing instrumentation is included. Execution occurred after the parent explicitly released the completed hardware diagnostic matrix's compute hold.

### Independent computation paths

For each `M=1,…,6`, the checker enumerates every distinct nonzero weight-at-most-two row set with `n=0,…,M`. A rectangular Gaussian elimination retains exactly the independent old row sets. The storage-variable columns remain labelled. Old row permutations are quotiented because equation ordering does not change the nullspace, minimum repair, or rank. Repeated old rows cannot be independent; appended rows are allowed to equal old rows and are included among dependent cases.

For every retained old matrix:

1. Enumerate **every** `u∈F2^M` and test `Au=0` by binary dot products. Graph information does not prune this enumeration.
2. For every nonzero candidate appended row of weight one or two, scan that complete kernel and compute the true minimum weight for each residual zero and one, or infeasibility.
3. Independently traverse the endpoint graph, apply the component-size formula, and compare the result with the brute-force minimum. Validate the graph-produced witness directly against all equations.
4. Independently Gaussian-eliminate the appended matrix and compare rank increase with the graph's endpoint-component condition.

The checker does not enumerate every possible previous `z` or `v`. Equation (1) proves that their only effect is the residual; both possible residuals are exhaustively covered. This reduction is part of the proof, not an assumed random-state test.

### Exact enumeration counts

| Stored coordinates `M` | All old row-set candidates | Independent old row sets | Rank-increasing appended rows | Dependent appended rows | Residual cases checked |
|---:|---:|---:|---:|---:|---:|
| 1 | 2 | 2 | 1 | 1 | 4 |
| 2 | 7 | 7 | 9 | 12 | 42 |
| 3 | 42 | 38 | 84 | 144 | 456 |
| 4 | 386 | 291 | 930 | 1,980 | 5,820 |
| 5 | 4,944 | 2,932 | 12,330 | 31,650 | 87,960 |
| 6 | 82,160 | 36,961 | 193,053 | 583,128 | 1,552,362 |
| **Total** | **87,541** | **40,231** | **206,407** | **616,915** | **1,646,644** |

There are 823,322 old-matrix/appended-row pairs. The checker evaluates 2,464,320 candidate vectors against old nullspaces, retains 86,040 kernel vectors counted across matrices, and inspects 1,760,697 kernel-vector/appended-row pairs. All 823,322 residual-zero cases attain zero. All 206,407 rank-increasing residual-one cases match the positive-cost formula. All 616,915 dependent residual-one cases are infeasible.

For `M=6`, the numbers of rank-increasing residual-one cases with exact minimum cost `1,…,6` are respectively

```text
[101187, 37830, 20610, 14400, 11250, 7776]
```

The 16 explicit fixtures cover balanced free components (`M=2,4,6`), path grounding (`M=1,…,6`), stored-center star grounding plus all old leaf point updates (`M=2,…,6`), and both residuals of a genuinely new cycle-closing edge. Separate tight-sequence checks cover `M=1,2,4,8,16,32,64`, totaling 127 appended equations. Each step preserves every old right-hand side, increases Gaussian rank by one, and records the target, residual, full repair vector, changed-coordinate count, and resulting state. These sequences attain the stated formula exactly.

Old rank-deficient systems are discarded before the graph/repair comparison, so the executable coverage does not extend to the generalized consistent-cyclic-old-system remark in Section 3 or check the forest converse on those discarded inputs. The large balanced sequences validate their constructed repairs and totals; they do not enumerate all `2^64` repair vectors. The arbitrary-size minimum theorem and potential bound remain the mathematical proofs above.

A separate same-track reviewer inspected the frozen source and raw data without editing, recompiling, or rerunning them, and found no blocking logic or circularity defect in the stated coverage. That review is recorded in `c8_adversarial_review.md`, SHA-256 `27d11e1a3205092e3d72f1785fb84221e65ce23a508abc01651af4a4d7b61cc4`. It is an independent team review of this certificate, not external peer review or a second execution.

### Content hashes

| Artifact | SHA-256 |
|---|---|
| Rust source | `187e4deab9d124be994a2ec8e69715080b257fd0a12b2f267fd3054e535dda26` |
| Executable | `281f058b5a94774c79271de9701b9d4d90dbea43d52afacf89ca450b9e8c6d5b` |
| Raw JSON stdout | `d9436b672aa5bcb66b17b4af9edfde3172f0a017da3ad47420b51e917bd0ccb9` |
| `rustc` executable | `5073422953727c9427a76b7fce03aa9404da46315e5a1e4965389512a41e8db0` |

The compiler hash covers the compiler executable, not all linked compiler libraries. JSON repair masks for the larger fixtures are exact integers; consumers must preserve integer precision. The checker is finite executable evidence and does not substitute for the arbitrary-size proof or a proof-assistant kernel.

## 10. Research disposition

The restricted-label caveat was separately resolved for a fixed decoder that
must support **all permutations** of a given distinct-label set: its affine
span is the sum-constant hyperplane, with dimension n-1. A zero-sum label set
can save one linear symbol, but eight three-bit labels still occupy the same
three bytes when reduced from24 to21 logical bits. A grounded-cycle encoding
also has legal label transpositions that change an entire prefix interval.
See [SLOT_LABEL_SPAN.md](SLOT_LABEL_SPAN.md) for the self-contained proof and its
reachable-state, packing and nonlinear-decoder exceptions. This appendix is
hand-proved and reviewed; it has no additional timing or executable certificate.

C8 rules out the inference that a spare variable, low query support, or a sparse repair for existing outputs suffices for cheap insertion of an arbitrary fixed new row. The exact obstruction is component size in the old nullspace. Its constructive repair is useful as an honest control and a source of adversarial workloads, but the known union-by-size idea, static graph assignment, and direct indexed-storage control prevent classifying this as an original performance breakthrough.

An engine candidate would have to add and account for row selection, rejection or rebuilding, exact membership, payload ownership, dynamic deletion, isolation, and persistence. Any proposal using lazy component offsets must explicitly change the query and auxiliary-state model and pay for those accesses. This checkpoint makes no decision to implement such an engine and no claim of competitive hardware performance.
