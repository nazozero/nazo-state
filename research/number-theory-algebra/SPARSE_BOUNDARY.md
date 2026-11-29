# Two-probe sparse encodings: exact structural boundary and a three-probe counterexample

Date: **2026-11-29**. This is a mathematical audit within the same independent number-theory/algebra research effort. No other contemporaneous nazo-state research was read. The initial report was prepared using reasoning, primary-source reading, and document writing only, while the root agent ran the hardware matrix. **No local computation overlapped that matrix.** After the root agent confirmed all 560 hardware cases had completed and explicitly released the compute hold, the finite Rust model certificate documented in section 9 was compiled and run. It records correctness counts, not performance data. No Git mutation was performed by this subtask.

## 1. Assessment

The proposed two-probe lemma is **true under its explicitly restricted model**. Its sharp conclusion is

\[
\max_e \operatorname{wt}(A^{-1}e_e)
=\max_{T\in\operatorname{components}(G-0)}|T|.
\]

Consequently, a worst-case bound of t materialized coordinate changes forces a row/column permutation of the encoding into independent square blocks of size at most t. This is a corollary of elementary binary incidence-matrix and tree-cut facts, with its derivation given below. **Novelty is unestablished; it should not be presented as a new general data-structure lower bound.**

The proposed three-probe family is also valid. It has arbitrarily many coupled variables, query supports and inverse-column supports at most three, and no nontrivial independent block-diagonal decomposition. It invalidates a direct extension of the two-probe structural conclusion to three probes. A separate rectangular star counterexample shows that one redundant stored cell also invalidates an unqualified extension to nonsquare encodings.

Neither construction improves plain point reads/writes on an already indexed array: the identity representation uses the same n field symbols with one read and one changed cell. A new storage contribution would require an additional problem constraint that makes direct indexing unavailable or inadequate, and a proof accounting for that constraint.

## 2. Exact model and what counts as a write

Fix \(n\geq1\), a matrix \(A\in\mathbb F_2^{n\times n}\), and stored state \(z\in\mathbb F_2^n\). The logical values are

\[
v=Az.
\]

Every logical value vector is permitted, so A must be invertible. Query i returns row i of A applied to z. Each row is nonzero and has support at most two. The layout, A, and the query-to-row correspondence remain fixed. There is no additional state storing pending corrections, raw v, alternative encodings, a log, or mutable metadata which changes the interpretation of z. Every completed update must leave the explicit stored vector equal to \(A^{-1}v\).

A nonzero update of logical coordinate i has

\[
\Delta v=e_i,
\qquad
\Delta z=A^{-1}e_i.
\]

Thus exactly the nonzero coordinates of that inverse column must change. Any implementation materializing this representation must write each affected logical cell at least once. A direct XOR update attains that number of changed cells if its support is known.

This is a statement about **one logical variable per storage cell**. If many one-bit variables are packed into a machine word, a physical instruction can modify several coordinates simultaneously. The support count remains an exact count of changed bits but is not automatically the count of CPU stores, cache lines, or persistence writes. The same argument extends componentwise to w-bit XOR values, one w-bit value per logical cell, when A acts identically on each bit position: any nonzero word delta changes every cell in the inverse-column support.

An assignment update must first obtain the old value to calculate its delta, unless the caller supplies that delta or the old value. The theorem counts changed cells, not all read-modify-write probes, arithmetic instructions, or address-generation cost.

## 3. The graph representation and rank theorem

Introduce vertex set \(\{0,1,\ldots,n\}\), where vertex 0 has fixed label \(z_0=0\). For each row of A:

- A singleton row \(e_j^T\) gives an edge \(\{0,j\}\).
- A two-element row \(e_j^T+e_k^T\), with \(j\neq k\), gives an edge \(\{j,k\}\).

Keep one edge per row. The initial object can be a multigraph if rows repeat, but it has no loops. It has exactly n edges on n+1 vertices. The matrix A is the transpose of its binary incidence matrix after deletion of the ground-vertex row.

### Lemma 1: rank equals n+1 minus the number of components

Let \(c(G)\) be the number of connected components, counting isolated vertices. Then

\[
\dim\ker A=c(G)-1,
\qquad
\operatorname{rank}A=n+1-c(G).
\]

**Proof.** For every graph edge \(\{j,k\}\), the corresponding equation in \(Az=0\) says \(z_j+z_k=0\), with \(z_0=0\). In characteristic two this is exactly \(z_j=z_k\). Hence z is constant on each connected component. The component containing 0 must have constant zero. Each other component has one independently selectable binary constant, and every such choice satisfies every row equation. There are therefore c(G)-1 independent kernel parameters. Rank-nullity gives the formula. This proof includes parallel edges and isolated variables. ∎

### Corollary 1: invertibility is equivalent to a tree

A is invertible if and only if G is connected. In the square case considered here, connectedness together with n edges and n+1 vertices means G is a tree. One way to see the last step is to take a spanning tree, which already uses n edges; no additional parallel edge or cycle edge can remain. Conversely, a tree is connected and Lemma 1 gives rank n.

In particular, an invertible matrix in this model must have a singleton row: without an edge incident with 0, the ground is isolated. Having only two-element rows cannot encode n independent logical bits into n variables over \(\mathbb F_2\).

This binary hypothesis is essential to the stated graph map. Arbitrary nonzero coefficients over other fields do not automatically impose equal endpoint labels. They need a different weighted-incidence argument; the present theorem is not asserted for them.

## 4. Exact inverse columns, blocks, and useful corollaries

Root the tree G at vertex 0. For an edge e, remove e and let \(C_e\) be the component not containing 0. Let \(\mathbf1_{C_e}\in\mathbb F_2^n\) be its vertex indicator on the variable vertices.

### Lemma 2: an inverse column is a cut-side indicator

\[
A^{-1}e_e=\mathbf1_{C_e}.
\]

Here the logical row index and edge index are the same fixed correspondence; \(e_e\) denotes the corresponding unit vector in logical-value space.

**Proof.** Edge e has one endpoint in \(C_e\) and the other outside, so its row applied to the indicator is one. Every other edge has both endpoints on the same side of the cut, so its row applied to the indicator is zero. Ground 0 is outside by construction. Thus \(A\mathbf1_{C_e}=e_e\). Invertibility makes the solution unique. ∎

This is constructive: updating the value on e flips exactly the rooted subtree on the far side of e. The related explicit encoding is

\[
z_j=\bigoplus_{e\in\operatorname{path}(0,j)}v_e.
\]

XORing adjacent endpoint path sums cancels their common prefix and leaves the value on their connecting edge, proving this expression directly.

### Theorem: the worst update is the largest branch at ground

Let \(T_1,\ldots,T_d\) be the variable components after deleting ground 0. Then

\[
\max_e\operatorname{wt}(A^{-1}e_e)
=\max_i |T_i|.
\]

**Proof.** Every edge belongs to one branch \(T_i\) or is its incident ground edge. For an internal edge, its component away from ground is contained in \(T_i\), so its support size is at most \(|T_i|\). The unique edge connecting \(T_i\) to ground has \(C_e=T_i\), attaining that size. Take the maximum. ∎

### Independent blocks

For each branch \(T_i\), collect its internal edges and its single edge to ground. This gives \(|T_i|-1+1=|T_i|\) logical rows. All of their nonzero entries lie in the \(|T_i|\) columns of \(T_i\), and no row from a different branch touches those columns. Consequently, after independent permutations of logical rows and storage columns,

\[
A=\operatorname{diag}(A_1,\ldots,A_d),
\qquad A_i\in\mathbb F_2^{|T_i|\times|T_i|}.
\]

Each block is itself a grounded tree incidence matrix and is invertible. Therefore all arbitrary value updates change at most t explicit logical cells **if and only if** every one of these branch blocks has size at most t. “Independent block” here means block diagonal under row and column permutations; it does not merely mean a layered or triangular dependency graph.

### Additional deductions

The number d of ground edges is exactly the number of singleton, one-probe rows. Since \(n=\sum_i|T_i|\leq dt\), an update bound t forces

\[
d\geq\lceil n/t\rceil.
\]

For t=1 every branch is a singleton, and A is a permutation matrix. The apparently encoded structure is just a reordered direct array.

Double-counting ancestor-edge/vertex pairs yields

\[
\operatorname{nnz}(A^{-1})
=\sum_e|C_e|
=\sum_{j=1}^n\operatorname{dist}_G(0,j).
\]

Thus the average changed-cell count for uniformly selected nonzero coordinate updates equals the average depth of a variable vertex. This average is distinct from the worst-case branch size. A balanced tree with a single ground edge can have logarithmic depths and still require **n writes** when the value on that ground edge changes.

For a given two-sparse matrix, this entire certificate can be found without explicitly computing its inverse: construct the graph, test connectedness, root it, and calculate subtree sizes. With at most 2n incidences, those tasks take O(n) time and O(n) auxiliary analysis space. This is an audit algorithm for a representation, not a newly efficient dictionary.

## 5. Three probes: connected coupling and a sparse inverse

Fix \(k\geq3\), let \(n=2k\), and split storage and logical coordinates into \(L_0,\ldots,L_{k-1}\) and \(R_0,\ldots,R_{k-1}\). Indices below are modulo k. Define N by

\[
N_{L_i,R_i}=N_{L_i,R_{i+1}}=1,
\]

with all other entries zero. Equivalently,

\[
N=\begin{pmatrix}0&B\\0&0\end{pmatrix},
\qquad B=I+S,
\]

where S is the cyclic shift on k coordinates. Every nonzero of N leads from an L row to an R column, and all R rows vanish. Therefore \(N^2=0\). For

\[
A=I+N,
\]

characteristic two gives

\[
A^2=I+2N+N^2=I,
\qquad A^{-1}=A.
\]

No experiment is needed for this identity. More generally, over any field, the same square-zero construction has inverse \(I-N\) and the same support pattern.

The explicit query equations are

\[
v_{L_i}=z_{L_i}+z_{R_i}+z_{R_{i+1}},
\qquad
v_{R_i}=z_{R_i}.
\]

Each query uses one or three cells. Each L column of \(A^{-1}\) has only its diagonal entry. Each R column j has support

\[
\{R_j,L_j,L_{j-1}\},
\]

so every nonzero logical update changes at most three materialized cells.

Define the variable coupling graph by joining variables that occur together in some query row. It contains the alternating cycle

\[
R_0,L_0,R_1,L_1,\ldots,R_{k-1},L_{k-1},R_0,
\]

and hence is connected. Its size 2k is unbounded. A nontrivial independent block-diagonal decomposition would partition variables so that no row touches two parts; that would disconnect the coupling graph, a contradiction. Thus bounded query/update support does **not** force bounded independent blocks in the three-probe model.

The directed off-diagonal graph of N is not strongly connected: all directed edges stop in R. This distinction is deliberate. The counterexample defeats an unqualified independent-block or undirected-coupling claim; it does not establish a theorem about matrices whose directed dependency graph is strongly connected. In particular, an upper triangular two-layer form is not the same as two independent blocks: L queries use R cells.

The construction is a structured shear with a square-zero off-diagonal part. The elementary identity \((I+N)^{-1}=I-N\) is not a new algebraic technique. The specific cycle-shaped support is a transparent falsification witness, with novelty unestablished.

## 6. A single redundant cell invalidates the square-model extension

Let there be n logical values but n+1 stored variables \(z_0,z_1,\ldots,z_n\), and define

\[
v_i=z_0+z_i\quad(1\leq i\leq n),
\qquad
A=\begin{pmatrix}\mathbf1&I_n\end{pmatrix}.
\]

This is a rectangular n-by-(n+1) matrix. Its variable coupling graph is a connected star on n+1 vertices, and every query has support two. Changing only logical value i by a delta is accomplished by changing leaf \(z_i\) by the same delta, leaving the center and all other leaves unchanged. Every such update therefore changes one cell, independently of n.

A concrete encoder/right inverse is

\[
B=\begin{pmatrix}0_{1\times n}\\I_n\end{pmatrix},
\qquad AB=I_n.
\]

It initializes the center to zero. More generally the center can be any fixed initial bit \(\gamma\), with \(z_i=v_i+\gamma\); the same leaf-only update rule remains valid. A has a one-dimensional kernel, generated by the all-ones vector, so no unique square inverse fixes the update support.

The notation \(z_0\) here denotes a **stored extra variable**, not the fixed external ground of sections 3–4. Confusing those two objects would incorrectly appear to contradict Lemma 1. This star refutes a claim that connected two-probe systems always require large updates when one permits redundant variables. It does not provide an advantage for point storage: choosing the center zero makes the effective data exactly the direct array, and the center can be eliminated rather than paid for.

## 7. Why these constructions do not yet supply a better state store

In the stated problem the logical coordinate i is already supplied to the query. Choose A=I and store z=v. This uses n independent symbols, answers a point query with one cell read, and changes one cell on a nonzero point update. Entropy already requires n bits for n unconstrained independent binary values, so the square invertible transform cannot save value space. Any row-description metadata, XOR work, or additional cell access is extra in this model.

The three-probe example is a counterexample to an overbroad structural claim, not evidence of a competitive algorithm. It gives one/three reads and one/three writes where a direct array gives one/one. Computing the cyclic addresses cheaply does not change this comparison because the direct-array coordinate is already known.

The actual dictionary problem introduces arbitrary external keys, dynamic membership, and a requirement to identify the relevant logical row or slot. The matrix above supplies none of that addressing information. Assigning each key a row and maintaining that assignment reintroduces a directory, perfect hashing, displacement information, or a retrieval construction. Its space and update cost must be included. Exact absent-key rejection also needs retained equality evidence or an injective key encoding; a sparse equation returning a value is insufficient.

A materially different problem could justify encoding, for example constrained row addresses, nontrivial aggregate queries, redundancy for fault tolerance, or storage placement constraints. Such a problem must be stated and motivated by the state-store workload. It cannot be added only to manufacture a benefit for this algebra.

Important exclusions from the two-probe theorem include:

- **Rectangular systems with extra storage.** With more variables than equations, a nonzero kernel can provide alternative update solutions. Inverse columns no longer uniquely determine the changed support.
- **Changing matrices or interpretation.** Dynamic A, relocations, remapping, or versioned/lazy corrections change the represented state model and require their own costs.
- **Packed cells and batched updates.** Logical support is not physical write count after packing; simultaneous updates may cancel where their supports overlap. The theorem concerns a worst-case individual nonzero update.
- **Adaptive or nonlinear algorithms.** The row-of-a-fixed-matrix model does not cover general decision trees, nonlinear encodings, or arbitrary cell-probe algorithms.
- **Concurrent and durable publication.** A small support does not make a multi-cell update atomic or crash-consistent. No synchronization or persistence theorem has been proved here.

## 8. Primary-source ledger and novelty classification

The proof above is self-contained. The following sources were inspected to establish prior-art context and avoid presenting elementary incidence/cut or sparse-factorization facts as a new breakthrough.

| Source | Version and inspected content | Relation to this boundary |
|---|---|---|
| P. Dankelmann, J. D. Key, B. G. Rodrigues, [Codes from incidence matrices of graphs](https://cecas.clemson.edu/~keyj/Key/dakero1Rev_UD.pdf) | Author-hosted manuscript dated 2012-01-06. Read section 2.2, Result 1, and section 3/Theorem 1 with its proof. | Binary incidence rank is \(|V|-1\) for connected graphs; vertex-label sums produce edge cuts. These are established ingredients. The paper does not claim our exact dynamic-update/block statement. |
| Joshua Brody, Kasper Green Larsen, [Adapt or Die: Polynomial Lower Bounds for Non-Adaptive Dynamic Data Structures](https://cs.au.dk/~larsen/papers/adaptordie.pdf); [journal version](https://theoryofcomputing.org/articles/v011a019/v011a019.pdf) | Read author manuscript dated 2014-10-31, definitions in section 1.3 and Lemma 3.3/proof. Journal publication is Theory of Computing 11(19), 2015. | Fixed XOR cells, XOR queries, and bit-flip updates are an established linear-data-structure model. The correspondence to depth-two linear circuits already counts query and update wires. Its broader lower bounds must not be replaced by our narrow square-matrix corollary. |
| Zeev Dvir, Alexander Golovnev, Omri Weinstein, [Static Data Structure Lower Bounds Imply Rigidity](https://golovnev.org/papers/ds.pdf); [arXiv:1811.02725](https://arxiv.org/abs/1811.02725) | Read section 1.2 and the dynamic-model footnote; initial arXiv submission 2018-11-07, STOC 2019 publication. | Sparse factorization is already a standard formulation of linear data structures; dynamic costs constrain both factors. Our identity workload has the trivial factorization I=I·I, so general rigidity hardness does not imply a useful lower bound here. |
| Noga Alon, Raphael Yuster, [Matrix sparsification and nested dissection over arbitrary fields](https://web.math.princeton.edu/~nalon/PDFS/sparsesystem1.pdf) | Read Theorem 2.1 and its construction; JACM 60(4), article 25, 2013. | An arbitrary matrix can be enlarged while preserving determinant, relevant minors, and rank up to the added dimension, with at most three nonzeros in each row/column. Extra dimensions and preserved algebra are charged. This does not say the inverse is locally updatable; sparse input and sparse inverse remain different conditions. |
| Martin Dietzfelbinger, Rasmus Pagh, [Succinct Data Structures for Retrieval and Approximate Membership](https://arxiv.org/abs/0803.3693) | arXiv v1, 2008-03-26; read abstract/model and retrieved the 19-page primary PDF. | Low-weight, almost-square random systems already underpin retrieval. Their semantics permit arbitrary answers outside the support. They are a relevant comparator if this route moves from fixed coordinates to key-selected equations, not a free exact-dictionary solution. |

The history search also found Tutte's 1965 *Lectures on Matroids*, but attempts to retrieve the full NIST scan timed out or exceeded the tool's size limit. It was not used as an inspected proof source. A recent personal-site essay describing local linear presentations was discovered; older inspected papers already establish the factorization framework, so the essay's novelty/publication status was not promoted. Dates inferred merely from search crawl labels were not used as publication dates.

No Lean or Isabelle artifact for the **exact block-boundary statement in this document** was inspected, compiled, or claimed. That does not imply no such formalization exists. The current status is a reviewed elementary proof plus primary-source prior-art context, not a machine-checked theorem or an originality certificate.

### Explicit classification

| Item | Current classification |
|---|---|
| Graph rank and tree characterization | Established incidence-matrix mathematics; self-contained proof reproduced for the model |
| Exact inverse-column cut support | Elementary tree-cut consequence; not an originality claim |
| Bounded-update iff bounded independent branches | Proved model-specific corollary; novelty unestablished |
| One-probe-row lower bound and average-depth identity | Derived corollaries; novelty unestablished |
| Three-probe square-zero family | Valid explicit counterexample; classical matrix identity; novelty unestablished |
| Rectangular two-probe star with one spare cell | Valid explicit scope counterexample; trivial right-inverse construction; novelty unestablished |
| New exact dynamic dictionary / performance improvement | Not established; direct-array dominance applies to the stated fixed-coordinate workload |

## 9. Executed finite certificate, after the compute hold was lifted

Repository artifact locations: [source](review/sparse_boundary_check.rs),
[raw JSON](results/sparse-boundary.json), and
[execution manifest](review/sparse-boundary-manifest.json). The manifest retains
the original execution directory and filenames as historical provenance. Copying
the source and raw result into these paths did not change their content hashes.

Reproduce from the repository root, writing the executable and fresh output to
temporary files rather than overwriting the original evidence:

```sh
rustc +1.100.0 --edition=2024 -C opt-level=1 -D warnings research/number-theory-algebra/review/sparse_boundary_check.rs -o /tmp/nazo-sparse-boundary-check
/tmp/nazo-sparse-boundary-check > /tmp/nazo-sparse-boundary-check.json
diff -u research/number-theory-algebra/results/sparse-boundary.json /tmp/nazo-sparse-boundary-check.json
```

The standalone source is `sparse_boundary_check.rs`, with no external dependencies and `#![forbid(unsafe_code)]`. It was formatted and compiled using Rust 1.100.0 / Edition 2024. Its raw stdout is `sparse_boundary_check.json`; the compiler/build/source hashes and exact commands are in `sparse_boundary_check_manifest.json`. The process returned exit code 0, and its raw JSON reports that every assertion passed. There is no timing code or performance field in the certificate.

The algebraic path uses Gauss–Jordan elimination on the augmented binary matrix [A|I]. The graph path independently constructs adjacency lists, traverses connected components, removes each edge, and computes the ground-side reachability cut. Every inverse column of every invertible enumerated matrix is compared with that independent cut indicator. The program also checks the exact maximum/branch equality, square block row counts, singleton-row bound for every t, and inverse nonzero/depth identity.

### Exact enumeration scope

For n=1,...,6, it enumerates every n-element subset of the \(n+\binom n2\) possible distinct nonzero row vectors of support one or two. Storage-variable columns remain labelled. Logical-row permutations are quotiented out: permuting A's rows only permutes its inverse columns and the corresponding edge/value labels, preserving every property checked. Any invertible matrix has distinct rows, so all invertible matrices in this size range are covered up to that justified row-permutation quotient. This is not an enumeration of every ordered matrix or of every matrix at arbitrary n. Five additional repeated-row singular fixtures check the multigraph rank formula.

| n | Candidate distinct row sets | Invertible cases | Inverse columns compared with graph cuts |
|---:|---:|---:|---:|
| 1 | 1 | 1 | 1 |
| 2 | 3 | 3 | 6 |
| 3 | 20 | 16 | 48 |
| 4 | 210 | 125 | 500 |
| 5 | 3,003 | 1,296 | 6,480 |
| 6 | 54,264 | 16,807 | 100,842 |
| **Total** | **57,501** | **18,248** | **107,877** |

The three-probe shear is checked for k=3,...,32, hence n=6,...,64: **30 cases**. Each case independently verifies N²=0, A²=I, a Gauss–Jordan inverse equal to A, maximum query and inverse-column support three, and connected undirected variable coupling.

The rectangular star is checked for n=1,...,63: **63 cases**. Each case verifies AB=I using rectangular binary matrix multiplication, query support two, encoder-column/update support one, and connected variable coupling. No square inverse is asserted for this model.

### Artifact and compiler identity

| Item | Identity |
|---|---|
| Rust release | `1.100.0` |
| Compiler commit | `0ef1bc386059596dada8fb65b50425aab2ea637a` |
| Compiler commit date / LLVM | `2026-11-09` / `23.1.5` |
| Host | `x86_64-unknown-linux-gnu` |
| `rustc` executable SHA256 | `5073422953727c9427a76b7fce03aa9404da46315e5a1e4965389512a41e8db0` |
| Source SHA256 | `497bbc5d6f0f7d07cce5e11c3ddfb94b543f13cd0551dc3413e99a89d95a593b` |
| Built checker SHA256 | `15d9aa8484f8bdb5b1a4a34662d6acad8eeeca9349046d7fcc0570fe7b00e36f` |
| Raw JSON SHA256 | `3ae44b8a0633739f217b641709ad39c5f48288e3a78bae52e2b2df2dcd49fbda` |

The compiler executable hash does not purport to hash every linked toolchain library. The checked source, explicit toolchain commit, and raw results provide the reproduction boundary. Finite checks support the implementation of this certificate; the proofs in sections 3–6 supply the claims for arbitrary sizes. This is not a Lean/Isabelle proof or a hardware benchmark.

## 10. Research decision

The useful research output at this stage is a precise rejection rule: a fixed square binary representation with at most two probes cannot promise globally coupled encoding and uniformly bounded explicit updates without reducing to small independent blocks. Three probes remove that particular obstruction but supply no automatic advantage. Continue toward an implementation only after identifying and proving an addressing, space, or workload benefit that survives the direct-array comparison. Otherwise preserve this result as a falsified route and model boundary, not as a new storage algorithm.
