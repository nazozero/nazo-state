# Models, bounds and candidate derivations

Status: independently derived restricted results and falsifiable hypotheses. Published mechanisms are credited in `sources/`. No result here asserts a new general-purpose data structure or a new unconditional complexity separation.

## 1. What can and cannot be asymptotically improved

Let keys come from a universe of size U; n keys are present; each independently chosen value has b bits; a machine cell holds w bits. The simplest logical state is a partial map. Real state storage adds deadlines, safe ownership, concurrent histories and optionally durable recovery. Each extra feature needs its own model.

| Operation / resource | Valid elementary bound or established regime | What it does not establish |
|---|---|---|
| Exact map representation | At least ceil(log2 binom(U,n) + nb) bits at fixed n, by injectivity of the encoding of all maps | No achievable dynamic layout, no update bound, no allocator or retained-version accounting |
| Word-sized unordered dictionary | Expected O(1) operations are achievable under appropriate randomized-hashing/space/adversary assumptions; a nontrivial query must obtain information about the stored state | No O(log n) lower bound from comparison sorting applies to unrestricted hashing; no hardware constant is implied |
| Arbitrary fresh string query | Worst-case exact equality/membership can require examining all query words; an adversary changes an unread word of a matching key | Trusted prepared identities or caller-supplied stable canonical handles change the input model |
| Returning / borrowing a value | Copying b independently relevant bits costs output bandwidth; borrowing a stable native V need not copy or inspect its whole payload | No universal b/w read lower bound for a callback that inspects only one field |
| Expiry report | Emitting z distinct required identifiers costs at least z output operations in a word-output model | A zero-output query need not scan: an exact maintained minimum is a counterexample |
| k-key transaction | If the answer depends independently on all k supplied values, each must influence the execution | Not every transaction needs k CAS instructions, a global lock or a global timestamp |
| Native lifetime | A paused invisible borrower and finite reuse require retained storage or additional lifetime information/exclusion | Not a theorem that every individual read needs a shared RMW; sessions can amortize coordination |
| Synchronous durability | Required recovery information must reach the promised stable domain before dependent publication/acknowledgment under the contract | No algebraic re-encoding removes physical storage latency; batching can share it |

The direct array for resolved fixed indices has one data-word read and one data-word blind write. It is the necessary mechanism control for a coding proposal on fixed positions. Hashing still needs key routing; coding does not make arbitrary keys into free indices. The full Nazo baseline is a different, stronger service and cannot be replaced by a fixed array in an engine-level table.

Cell-probe computation is free. Word RAM counts allowed word operations and fixes the word size. Real CPUs additionally have serial dependence, cache lines, translation, coherence and scheduling. A fewer-probe theorem is useful but is not a cycle count. Conditional ETH/SETH or algebraic-model bounds retain their premises and cannot be silently promoted to general dynamic dictionary bounds. See `sources/dynamic-bounds.md` for exact published theorem scopes.

## 2. Executable recent construction: robust information retrieval

Source: Mazor–Pass, [ECCC TR26-347, §5](https://eccc.weizmann.ac.il/report/2026/347/download/), 2026-11-25. The source's RIR primitive is an ingredient in a fixed-request geographic counting algorithm, and explicitly relates to index coding. Our prototype examines its finite linear identity; it does not implement or validate the complete ETH proof.

Fix k>=1, 0<=d<k, Omega={T subset [2k] : |T|=k}, and L=|Omega|=C(2k,k). Define the Johnson distance j(S,T)=|S minus T|. In the restricted retrieval model, querying S may read all hints and raw data only at T with j(S,T)>d. Ordinary point lookup has no such restriction. This artificial access restriction is a locality/erasure model, not a property of the current engine.

For independent values x_T in an abelian group, set h_U=sum_{T disjoint U} x_T for every |U|<=d. Expanding the truncated inclusion–exclusion sum gives

    x_S = sum_{U subset S, |U|<=d} (-1)^|U| h_U
          + (-1)^(d+1) sum_{j(S,T)>d} C(j(S,T)-1,d) x_T.

**Proof.** The coefficient of x_T in the first sum is sum_{i=0}^{min(j,d)}(-1)^i C(j,i). It is 1 at j=0, 0 when 1<=j<=d, and (-1)^d C(j-1,d) for j>d. The correction cancels the final case. Equal cardinalities imply j=0 iff S=T. This proves the identity for every independent vector, not just sampled inputs.

For u64 XOR words, signs disappear and even coefficients vanish. This is a precise changed representation of the finite identity. It must not inherit the paper's rational-coordinate bit-length claim without a new calculation.

### Candidate A: explicit eager hints

Maintain every h_U after each update. Exact counts:

    H = sum_{i=0}^d C(2k,i)                  stored hint words
    F = sum_{i=0}^d C(k,i)                   hint RMWs per nonzero XOR update
    Q = F + sum_{j>d, C(j-1,d) odd} C(k,j)^2  hint plus raw-word reads

The stored data word is updated as well. Precomputed routing/support lists, preprocessing, and their reads/space are additional costs. These formulas are for this representation, not lower bounds for all possible encodings.

For 0<=d<k, F>=1 and the j=d+1 layer has coefficient one, so Q>=2. A direct indexed read needs one word. Thus A cannot improve the point-query *probe count* in the equal-cost model. This does not refute RIR's restricted-access or SAT applications, and it does not prove every CPU timing ordering.

### Candidate B: quotient the hints to only the needed recovery equations

Rather than retain all original coordinates, choose a different linear hint matrix G and require x_S to be recoverable using its allowed raw slots. A merely low-rank G can still have dense columns; jointly minimizing row space and update fanout is necessary. This is the established connection between dynamic linear data structures, depth-two circuits and index coding, not a new field or an original algorithm by renaming it.

We first solve a strict boundary case: each input appears in at most one hint. This admits an exact characterization and tiny independently checkable witnesses, below. The resulting parity grouping is a strong prior-art control for A, not a claimed breakthrough.

### Candidate C: postpone hint maintenance in a bounded delta log

Let current data be x=x0+Delta and hints encode x0. A decoder that uses stale hints and current far data is wrong unless it adds the contribution of pending deltas to the hints it reads. The exact correction coefficient for an update at T is

    c(S,T) = sum_{i=0}^{min(d,j(S,T))} C(j(S,T),i) mod 2.

An append-only implementation scans the pending log and XORs each delta whose coefficient is one. This is correct by linearity. It costs one scan of all r pending entries per query, before amortized flush work. A bounded buffer flushes when full and at final drain, applying every pending delta to the F affected hints. Repeated same-slot updates can be coalesced, but that needs another representation and is known batching; it is not free in this implementation.

Falsifiers: alternate updates/queries; fill the pending buffer before a read; burst writes then charge final drain; repeat one slot to expose potentially avoidable work. This literal C can be rejected without proving an impossibility for all lazy or adaptive encodings.

## 3. Restricted one-hint-update characterization

**Model.** Independent bits x in GF(2)^L. H fixed scalar hints y=Gx. Each column of G has Hamming weight at most one. Raw slots remain separately stored. The exact decoder for S sees all hints and any allowed raw slots j(S,T)>d, but no forbidden slot, no extra persistent value-dependent metadata, no free old transcript and no input restriction. The matrix and raw-slot addresses are fixed independently of x. Computation/adaptive selection within the allowed information is unrestricted.

**Lemma.** Recovery for every S is possible iff every column is nonzero and each row's support is a group in which every distinct pair S,T has j(S,T)>d. Empty rows may be discarded.

**Necessity.** If the S column is zero, changing only x_S alters no visible information for query S. If S,T share a hint and j(S,T)<=d, flipping x_S and x_T leaves that hint's parity and every other hint unchanged; it changes no allowed raw slot for query S. Two inputs are indistinguishable but have different requested values. No decoder, linear or otherwise, can be exact. Since each column has at most one nonzero, nonempty rows partition the inputs.

**Sufficiency.** Store the parity of each group. To recover S, read its group parity and all other group members, which are allowed, then XOR. Updating one data word changes exactly one hint word. For a group of size a, query reads exactly a words: one hint and a-1 raw words. The identity lifts bitwise to arbitrary u64 values. This proof concerns a serialized fixed-slot object, not concurrent native values.

The problem is therefore a partition into constant-weight codes, or equivalently a clique cover of the side-information graph. These are established constructions. Let A(2k,2d+2,k) be the maximum size of a binary constant-weight code of length 2k, weight k and minimum Hamming distance 2d+2. Then

    H >= ceil(L / A(2k,2d+2,k)).

Every t=k-d subset can occur in at most one member of a code, since two members sharing it would have distance at most d. Counting these subsets gives

    A <= floor(C(2k,t)/C(k,t)).

This packing bound is not always attainable, and the best partition can require more groups than ceil(L/A). A finite exact-cover computation must not silently replace either inequality with equality.

**Exact boundary d=k-1.** The only allowed raw slot is the complement. The packing bound gives A<=2, and complement pairs partition Omega into L/2 groups. Hence H=L/2 is optimal in this one-hint-update model. Each read uses two words and each nonzero update changes one hint plus the original data slot. This is complementary-pair parity, a familiar code, and violates a hint budget below L/2 words. It does not replace the source theorem for delta<1/2 and a much shorter hint.

## 4. Counterexamples that block promotion to an engine

### A coherent vector is necessary

Take k=2,d=1, query S={0,1}, and update T={0,2}, initially all zeros. T is a forbidden raw slot for S and x_S remains zero. The query uses h_empty,h_{0},h_{1}; only h_empty and h_{1} change. If a writer changes h_empty first and a reader observes that change before h_{1}, the decoder returns one, although x_S has always been zero. Making each hint an atomic word does not remove this sequentially consistent interleaving. A snapshot, exclusion or another proved publication protocol is necessary.

### Arbitrary native values cannot be recovered by XOR

A non-Clone native V with identity, interior layout and destruction obligations has no general additive-group operation. An XOR-coded u64 result is an owned reconstructed value, not a reference to the stored V. Even when bytes are serializable, reconstructing them does not automatically produce a sound borrowed object. A general engine would retain native V and use codes only for metadata, or impose a different API contract. Either route requires a new proof and measurements.

### Logical TTL is still per record

The parity of current payloads does not prove that a requested record has a future deadline. Expiration could be encoded as data but its queries, updates, clock sampling and coherent publication must be counted. An expired value's physical participation in a code is not permission to return it. Generic retirement cannot free a word still needed by a decoder without repairing its equations.

## 5. Planned discriminating evidence

- Exhaustive coefficient identities for small k,d and all basis vectors; independently recompute in Python.
- Differential mutable histories for A/B/C, including zero deltas, all-zero/all-one words, repeated updates, flushes and final drain.
- Exact partition search only at explicitly finite sizes, with complete search status and a separate witness checker.
- Minimal stale-hint and mixed-publication counterexamples.
- Source-operation counts and allocated vector capacities; separate address-list traffic from payload traffic.
- Exploratory CPU timings only after a published source freeze. No PMU, exclusive-host or complete-engine claim is permitted by the present environment.

## 6. Certified continuation: two-hint update boundary

For k=3,d=1, allow each column of the fixed GF(2) hint matrix to have weight
at most two, with all twenty input bits independent and the same forbidden
raw slots. The exact optimum is **H=6**.

The lower bound is now supported without using the old solver report. A
weight-one/two column is a graph edge on H+1 vertices after adjoining a ground
row; exact recovery is equivalent to the target edge being a bridge in its
forbidden-edge subgraph. At H=5, four pairwise forbidden anchor columns must
form one of six forest types. Their four separating decoders have two cut
choices each, reducing every possible representation to 96 cases. A complete
9,047-node / 2,582-leaf branching certificate excludes them all, independently
replayed by set/BFS connectivity and a standalone binary-rank checker. The
latter also classifies all 1,365 four-edge subsets of K6: 1,080 are forests
and all belong to the six types. See `GRAPHIC-OBSTRUCTION.md`,
`REVIEW-GRAPHIC.md` and the three `evidence/graphic-obstruction*.json` records.
This is an independently checked finite certificate with a reviewed
mathematical reduction, not a Lean formalization.

Padding excludes H<5 as well. For the upper bound, color each triple S by
sum(S) modulo 6; two triples at Johnson distance one exchange different
coordinates, so their colors differ. One parity hint per color is valid,
uses column weight one, and gives H=6. Thus allowing a second hint write
cannot save a hint in this instance. No analogous assertion is made for
other forbidden-set systems, weight-three columns, vector/nonlinear codes,
changing representations or general state engines.

The bridge equivalence is general to finite forbidden-set systems, and
therefore remains a useful mathematical tool beyond this negative instance.
The continuation also studies exact weighted-cut decoder optimization and
coordinate/residual quotients separately; none is rejected by the initial
prototype timings. Prior-art graphic representation, index coding and
minimum-cut algorithms are credited rather than renamed as inventions.
