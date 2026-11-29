# Construction transfer: changing the represented information

Date: 2026-11-29, Asia/Shanghai. Continuation of Issue #19 from C6. Only this investigation and published external sources were read. No experiment was repeated and no hardware result is introduced here.

The purpose of this follow-up is to identify algebraic relationships that can remove work, rather than tune the existing eager or append-only prototypes. Two independent recent constructions were examined: shared partial products in the 2026 thin-matrix algorithm, and history-independent compressed trees published at SODA 2026. Neither direction is rejected because its first implementation would be slow, its present theorem is finite/restricted, or it does not yet implement the engine. The local lemmas below are useful regardless of those engineering questions.

**Evidence classes.** The source constructions are prior art. The proofs below are independently derived elementary linear algebra/information arguments, not claims to have invented those subjects or obtained a new general lower bound. The adaptive factorization problem in Section 5 is a research question. No new Rust implementation or full-engine performance result is claimed.

## 1. Two source constructions and their verified scope

### 1.1 Shared boxes in a thin matrix product

Alman and Vassilevska Williams, [arXiv:2610.06783v1](https://arxiv.org/html/2610.06783v1), 2026-10-05: inspected Sections 2.2, 2.4 and 4.1–4.4, particularly Theorem 24, Lemmas 27–29 and the encoding/box/query decomposition. The construction groups leaves of a tensor recursion into reusable partial sums, sharing encodings across tiles. For fixed polynomially bounded integer matrices, Theorem 24 gives preprocessing/space `O(N^2 log^2(D)/D^gamma)` and online entry queries `O(D^q log D)`, for each fixed `q>0` and `epsilon<ln(4)/(5 ln(10))`, with `2<=D<=N^epsilon` and some `gamma>0`. It gives no update algorithm. This is a concrete construction for avoiding repeated aggregate computation, not merely a better exponent.

The [formalization scope](https://github.com/anthropics/formal-math/blob/main/3sum-apsp/README.md) distinguishes its word-RAM statements from mathematical identities and excluded real-input running times. This follow-up read the actual `ThinPair`, `IsDataStructure`, `HasDataStructure` and `Items.Theorem_24` definitions in [PaperStatements.lean](https://github.com/anthropics/formal-math/blob/main/3sum-apsp/PaperStatements.lean), blob `158248acf61ca4cef6341cf131028114b1a8ca3e`. The definition quantifies over arbitrary sequences of queries on one preprocessed fixed pair. It has no interleaved update operation. Input cells are separate from the retained-space extent; temporary restored cells and query writes have their stated scope. These distinctions matter to a complete cost ledger. No Lean dependency closure, Comparator or second kernel was executed here.

[Cornell's October 26 seminar record](https://www.cs.cornell.edu/events/theory-seminar/truly-subquadratic-3sum-and-truly-subcubic-apsp-triangles-sparse-lopsided-graphs) confirms named researchers' mathematical engagement with the construction. A seminar announcement is not an independent complete proof replay. The manuscript and formal statement remain the sources for technical claims.

### 1.2 Canonical recursive encoding and movable virtual components

Kuszmaul, Liang and Zhou, [arXiv:2510.19175v1](https://arxiv.org/html/2510.19175v1), 2025-10-22; [SODA 2026 publication](https://epubs.siam.org/doi/10.1137/1.9781611978971.138), published 2026-01-07: inspected Proposition 2.1, Sections 3–5, failure handling and Section 6. The fixed-randomness treap is determined by the current key set; recursive encodings avoid separately paying for arbitrary tree history. The intermediate compressed treap occupies `log2 binom(U,n)+O(w)` bits, plus a shared polynomial lookup table, with expected `O(log^3 n)` updates, `O(log^2 n)` queries and temporary `O(nw)` bits. It is a building block, distinct from the final theorem's faster blocked structure.

Section 5.1's adapter theorem combines two logical word arrays without payload slack: a word access translates to one output-word access, while resize can move `O(log L)` words. External lengths and an `O(L_max^3)`-word table are required. Recursive access additionally pays for translation depth. The paper credits these adapter ideas to Li–Liang–Yu–Zhou's earlier *Dynamic Succincter*; they are not a 2026 invention. No Lean proof or runnable implementation of the 2026 compressed treap was located in targeted searches. Publication is verified; local formal or implementation certification is absent.

This direction really removes representational information: multiple histories no longer force multiple encodings of one set. It need not remove the information that queries still distinguish. The transfer below concerns that distinction, rather than copying a treap into the engine.

## 2. Exact dynamic sensitivity of shared algebraic work

### 2.1 A finite difference, including cancellations

Work over a field `F`. Flatten one tile's inputs into vectors `x` and `y`. Let fixed matrices `E`, `F0` form its two encodings, and let `M` aggregate leaf products into maintained boxes:

`h(x,y) = M ((E x) odot (F0 y))`.

Here `odot` is coordinatewise multiplication; `F0` is a matrix name, not the field. Low-order leaf terms read directly at query time remain separate. This finite algebraic abstraction covers box sums; it is not a transcription of the full integer word-RAM implementation. Field arithmetic and integer bit growth require separate accounting when transferring between models.

For an input increment `u`, with `y` fixed,

`h(x+u,y)-h(x,y) = K_y u`, where `K_y = M diag(F0 y) E`.

This follows by distributing each product. It holds in every characteristic. Consequently the number of materialized box coordinates that actually change under a nonzero single-coordinate increment `u=delta e_i` is exactly `nnz(K_y[:,i])`. This count is representation-specific: it lower-bounds stores only when those exact box coordinates must remain individually materialized. Encoding maintenance, coefficient computation and routing are additional costs.

Counting every syntactically incident leaf would be an upper-bound method, not an exact lower bound: opposite terms can cancel. Computing `K_y` explicitly may itself cost substantial time and space, and a change to `y` can invalidate it. This provides a concrete mathematical discriminator: determine the derivative matrix and its structure before concluding that every apparent edge in a computation graph must be maintained.

If both factors change, the exact identity is

`h(x+u,y+v)-h(x,y)`

`= M((E u) odot (F0 y) + (E x) odot (F0 v) + (E u) odot (F0 v))`.

The mixed term is necessary. At `x=y=0` and `u=v=1`, even the one-leaf example changes from zero to one although both separate first-order terms vanish. Thus independent stale deltas cannot be combined by omitting their interaction. Conversely, if a structural identity makes this mixed term zero for the permitted update subspaces, that is a real source of removable work worth searching for.

### 2.2 A constructive coordinate reduction lemma

**Model.** Hold `y` fixed. Permitted accumulated changes to `x` lie in a known subspace `U=im(B)`. We retain the complete box vector through an invertible linear change of its `H` coordinates. Count coordinates that can change over *any* permitted update, not worst-case operation time. The basis is fixed during this phase. If an input update arrives as `u` rather than basis coefficients, finding coefficients `a` with `u=B a` is additional work; membership in the subspace is not a free oracle.

**Lemma.** The minimum number of ever-changing coordinates is

`r_y = rank(K_y B)`.

**Construction.** Choose a basis of `im(K_y B)` and extend it to a basis of `F^H`. The inverse basis matrix `T` maps that image onto the first `r_y` coordinate axes. Store `z=T h`. Every allowed change `K_y B a` changes only the first `r_y` entries of `z`; all remaining coordinates stay fixed. Recover any box vector using `T^-1 z`, or transform a query row `d` to `d T^-1`.

**Necessity.** If only `s` coordinates can ever change, the transformed image lies in an `s`-dimensional coordinate subspace. Invertibility preserves rank, so `s>=r_y`. This is independent of any solver output.

The result removes redundant maintenance coordinates, but promises no simultaneous sparsity for `T K_y B` and `D T^-1`, where `D` is the query decoder. Dense basis matrices can exchange update cost for query cost. Finding a coordinate system that improves both is the research problem; rank alone does not solve it. If the opposite factor changes, `T` may cease to have the asserted property and any basis transition must be charged.

**Hand-checkable witness.** Over `GF(2)`, let `h=(x1+x2, x1+x3, x2+x3)` and permit the correlated increment `(a,a,0)`. Then `delta h=(0,a,a)`. Store `z=(h1,h2,h2+h3)`. Only `z2` changes. Reconstruction is `h1=z1`, `h2=z2`, `h3=z2+z3`. Two required writes in the original box representation become one without approximation. This example is not an engine algorithm or an originality claim; it demonstrates why original-coordinate fanout is not an invariant impossibility barrier.

### 2.3 A transfer ledger for an evolving representation

For a finite history, count

`C = P + sum C_update + sum C_query + sum C_basis-change + C_end`.

`P` includes reading inputs, generating encodings, constructing boxes and support descriptions, and computing the chosen basis. `C_update` includes the raw state operation and encoded/box changes. `C_query` includes all low-order leaves, box values, transformed decoder coefficients and address calculation. `C_basis-change` includes computing a new representation, migrating current state, and preserving any old representation that still has observers. `C_end` includes any mathematically required repair or explicit final output; it is not silently set to zero for a representation with deferred debt.

A permanently exact quotient representation may have no deferred repair at all. Such a construction should be evaluated by its own invariant, rather than forced to reconstruct obsolete boxes solely because the original prototype did so. Ordinary memory reclamation and requested destructor/durable effects still remain in its operational ledger. This separates a potentially removable algorithmic obligation from an actual semantic obligation.

## 3. A canonical residual state instead of an event log

The following joins the two source ideas without claiming that their combination is original: group updates by their exact observable effect, then encode that effect rather than the history that produced it.

### 3.1 Exact residual quotient

Let the accumulated update parameter be `a in GF(q)^b`. Hints would change by `G B a`, and the family of permitted correction queries is the row set of a fixed matrix `A`. Thus all correction answers are

`R a`, where `R=A G B`.

Assume a correction subsystem has no access to another value-dependent copy of the residual, no free transcript, and must answer all these queries exactly. Its bounded state representation includes any length tag or address metadata that encodes value-dependent information. Other fixed data and matrices may be known. Let `r=rank(R)`.

**Lemma.** A correction state of `r` field symbols is sufficient, and every exact deterministic fixed-width state encoding requires at least `ceil(r log2(q))` bits. Nonlinear decoding cannot avoid this information count.

**Proof/construction.** Factor `R=L C`, where the `r` rows of `C` form a basis of the row space of `R`. Store `s=C a`. Update `a <- a+delta e_i` changes `s <- s+delta C[:,i]`. Query `j` returns `L[j,:] s`. There are exactly `q^r` possible answer vectors. Two parameters with different answer vectors must have different encodings, so at least `q^r` states are required. Parameters with the same answer vector are precisely the cosets modulo `ker(R)`. This establishes sufficiency and necessity under the stated information model.

This is a canonical sufficient statistic of the residual. Its dimension depends on independent observable effects, not the number of logged update events. It can therefore eliminate scans that grow with event count. However, it has construction cost, coefficient storage, `nnz(C[:,i])` update traffic and `nnz(L[j,:])` query traffic. A row-space basis chosen only for rank can be a poor locality choice. Fixed `GF(2)` coefficients can act bitwise on u64 lanes; an arbitrary finite-field implementation needs its own arithmetic-cost model.

If all scalar point values are queryable and the update space is unrestricted, the corresponding observation map can have full rank. That fact explains where this *particular compression* stops; it does not refute algebraic acceleration for routing metadata, constraints, aggregates, restricted access or a representation with additional side information.

### 3.2 Query-family expansion is a distinct operation

Suppose only `s=C a` has been retained. A new linear correction `ell a` can be answered exactly from `s`, for all `a`, **iff** `ell` belongs to the row space of `C`.

Sufficiency is linear combination. For necessity, if `ell` is outside the row space, there is a vector `v in ker(C)` with `ell v!=0`: extend a row basis, or use the annihilator identity `row(C)=ker(C)^perp`. Parameters `a` and `a+v` have identical retained state and different new answers. Even a nonlinear decoder cannot distinguish them.

For example, retaining only `a1+a2` supports parity after arbitrarily many updates using one field symbol. It cannot later answer `a1`: `(0,0)` and `(1,1)` are indistinguishable over `GF(2)`. Keeping a recoverable raw representation or expanding the basis *before* discarding that distinction permits more queries, at an explicit cost. This is an information boundary on the proposed subsystem, not a restriction we may silently impose on the public engine API.

### 3.3 When a final drain can actually disappear

For a fixed correction workload, the invariant `s=C a` remains exact indefinitely; a flush is not needed merely because many updates occurred. Initial constants may be absorbed into the same coordinates. The append-only prototype's final flush is therefore not a universal requirement of exact linear state.

If an external contract requires the original hints themselves to be individually available at the end, the observation matrix must include the identity on those hints, and the rank/cost changes accordingly. If the implementation instead keeps this exact representation as its permanent state, reconstructing obsolete coordinates is unnecessary. Closing a process, reclaiming a native object, acknowledging a durable write, or retiring an old reader version is a different event and cannot be erased by this algebraic observation.

This provides a constructive next route: replace a history-based pending buffer with a proved sufficient statistic, then search for locality-preserving factors. Repeated updates and cancellation are useful first cases, but a small working example is only the start of the mathematical question.

## 4. What canonical compression can remove, with all remaining costs visible

The compressed-tree construction suggests a semantic approach to space: fix randomness and ask whether multiple physical descriptions are needed for one observable state. Distinct insertion orders, empty administrative nodes and redundant coordinate choices need not always survive in a canonical encoding. This is a plausible source of smaller metadata working sets and less bookkeeping, independent of immediate CPU speed.

For a logical set `S` of `n` keys from `[U]`, with independent `b`-bit payloads and `t`-bit deadlines attached to each key, a simple counting model has

`binom(U,n) * 2^(n(b+t))`

possible states. Its encoding needs at least `log2 binom(U,n)+n(b+t)` bits when every combination is permitted and later observations can distinguish them. This formula does not apply unchanged if deadlines are constrained, shared or derived. It also does not include arbitrary native objects, live reader versions, allocator alignment or persistence logs. Those need their own observable state model.

The opportunity is to identify *which* metadata is derivable and avoid representing it twice. It is not necessary to insist that payload bytes themselves have useful linear structure. A metadata-only candidate may leave each native value in stable storage while changing the representation of routing, validity or ownership obligations. That retains a potential Zero-Copy route, but indirection, stable-slot metadata and retired storage must be counted. Whether their cost outweighs the compression is an empirical question for a future correct candidate, not a mathematical reason to stop now.

For a blocked candidate with `B0` components of at most `m` keys and one shared table, the complete space expression must include

`sum S_component + S_directory + S_table + S_temporary + S_payload + S_live_versions`.

Preprocessing includes building the table once, initializing randomness and encoding each component; a table is amortizable, not free. Queries pay directory lookup, recursive decoding and nested address translation. Updates pay changed symbols, VM movement, parent-size metadata, possible rebuilds and publication. Final disposal pays real owned-value destruction and memory reclamation. For the intermediate treap, the table's polynomial degree/constants and temporary space are decisive unknowns for any runnable construction. The final paper theorem's blocking strategy must be analyzed separately if adopted.

These are still valuable mathematical mechanisms even if their first Rust realization is slower. A successful transfer could be a theorem eliminating redundant metadata, an exact smaller residual state, or a lower bound isolating the remaining locality obstacle; it need not be an immediate replacement for the engine.

## 5. The next precise mathematical problem

### 5.1 Locality-preserving quotient factorization

Given an exact update-to-observation map `R` over `GF(2)`, seek factors `R=L C` minimizing three separate quantities:

- stored coordinates `s` (rows of `C`);
- maximum update fanout `max_i nnz(C[:,i])`;
- maximum query support `max_j nnz(L[j,:])`.

Rank supplies the minimum `s` without locality constraints. It does not supply the joint optimum. Allowing `s>rank(R)` can reduce both locality costs and may be worthwhile. This fixed linear formulation is established dynamic-linear-data-structure/depth-two-circuit territory: [Brody–Larsen, Lemma 3.3](https://theoryofcomputing.org/articles/v011a019/v011a019.pdf) explicitly gives the bit-cell wire/probe correspondence. Our open direction is the **structured, changing** family produced by shared boxes and declared update/query subspaces, with transition work included. It must not be renamed and advertised as a newly invented field.

Two falsifiable constructive questions remain:

1. For the thin-product box matrix, does its combinatorial cube structure permit sparse derivative factorizations that generic elimination misses? In particular, can mixed updates from two nontrivial subspaces have identically zero cross term while retaining useful observations? A symbolic factorization or a counterexample to the proposed subspaces is the next discriminator; current timing is irrelevant to that proof.
2. For a sequence of declared query families, can a canonical residual basis be expanded/restricted with work proportional to genuinely new observable directions and small coefficient support, while keeping a recoverable source for any public query? The proof must charge conversions and establish when a discarded direction can never matter again. An adversary alternating two incompatible sparse bases is a required falsifier of any optimistic amortization claim.

Neither question is settled by the H=5 graphic obstruction or the existing finite timing matrix. Those results concern different restricted objects.

### 5.2 Staged evidence, without prematurely discarding the direction

1. Publish a precise family, field, update subspaces, observable rows and side-information model. Derive identities and a minimal explicit positive construction or negative witness. Restricted results remain publishable research evidence.
2. For any finite certificate/search, save source and expected outputs before execution; independently check the returned factorization or obstruction. Include zeros, cancellation, rank changes, query expansion and the mixed-delta example above.
3. Prove a parameterized statement or isolate the obstacle to generalization. Inspect prior art before attaching an originality label. Optimize actual information and locality rather than only a particular program's constants.
4. Only after the model is stable, implement the smallest safe Rust 1.100.0/Edition 2024 witness and measure exact operation/space counts. Semantics and hardware admissions are separate evidence stages. Formal hardware comparisons await verifiable isolation and PMU access; their absence does not prevent these mathematical steps.

## 6. Recovery and limits of this work package

No benchmark, SAT solve or exhaustive search was executed by this work package. The proofs and two hand-checkable examples above are self-contained; an independent mathematical review is still requested before promoting them to accepted checkpoint conclusions. `sources/transfer-followup.json` records inspected source identities, search limitations and exact next actions.

The next researcher should start with Section 5's two questions and Sections 2–3's models. Do not rebuild the 228-case matrix. Do not interpret these scoped deductions as a solved generic storage problem. Do not infer that the two construction families are exhausted merely because the current representations still carry costs.
