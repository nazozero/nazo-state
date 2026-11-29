# Prior-art and production-scope audit: contextual home-bit permutation model

Audit date: **2026-11-29 UTC**. Reviewer: same-team source auditor, independent of the construction and solver implementation. Inputs were `RANK_MODEL.md` and `PERMUTATION_RELAXATION.md` in this team's `research/round2-math-foundations/` directory, plus public primary literature. The production mapping also checks only the expressly authorized frozen first-round commit `5fc11dd75f7d51daad150d85bee7c238cb87e671`, `src/lib.rs` and selected declarations/read paths of `src/store.rs`. No other Nazo round-two branch, issue, or candidate was read. No implementation, solver run, timing, or benchmark was performed for this audit.

## Finding

The general framework is established: implicit dictionaries encode information through key permutations; rewrite codes permit several physical states per message and choose a reachable representation of the next message; permutation groups and cosets supply small constructions; deletion codes and Cayley graphs supply related metrics and counting arguments. None of those ideas, nor finite SAT encoding or the current small group formula, should be presented as newly invented here.

The specific finite question is narrower: **can immutable visible residues plus physical arrangement encode the hidden home assignment, with no additional metadata, under all legal insertions and deletions and at most one surviving exact identity changing physical position per primitive operation?** Among the primary sources actually read, I did not find a construction or numerical theorem satisfying all these constraints. This is a bounded literature finding, not a priority determination or a proof of nonexistence.

Even a positive finite answer would not establish a useful generic Rust state-store design. A competent packed home-bit plane is a very small control. The embedding, decoding, movement, and publication costs in §5 must be resolved before engine integration.

## 1. Model features that must survive a transfer

Let an exact layout specify each occupied slot's identity `(q,h)`, with `h in {0,1}` and no repeated exact identity. The associated `V` is opaque. Let `F(s)` erase the homes from exact layout `s`, retaining the visible residue and empty-slot pattern. A decoder must recover the home **at each occupied physical slot** from `F(s)`. Recovering only the logical key set is insufficient when both `(q,0)` and `(q,1)` occur: swapping their opaque values changes the association while leaving the residue pattern unchanged.

An active family `A` therefore obeys two different conditions:

1. **Visible unambiguity:** if `s,t in A` and `F(s)=F(t)`, their complete home assignments at occupied slots agree.
2. **Operation closure:** for every `s in A` and legal request `o`, some `t in A` represents the requested result and changes the physical slot of at most one surviving exact identity.

Unused visible states and several permitted layouts for one logical set are allowed. Rank equivariance, when assumed, is an additional restriction on this family. Rank relabeling during normalization is not a physical movement. Survivor comparisons must use the stable union of old/new identities.

The relation for a delete-then-reinsert home change has two separately bounded primitive steps. In the full, all-distinct permutation relaxation, its nonidentity relative permutations are transpositions involving the changed residue and 3-cycles involving that residue. It is not the unrestricted transposition graph. This audit accepts the local derivation in the team model; it makes no new claim about full closure.

## 2. Closest primary sources, read extent, and exact mismatch

### S1. Classical implicit dictionaries: permutation bits are established

Gianni Franceschini and Roberto Grossi, **Optimal Implicit Dictionaries over Unbounded Universes**, author manuscript dated 2005-02-27; journal publication *Theory of Computing Systems* 39(2), 321–345 (2006).

Primary manuscript: <https://pages.di.unipi.it/grossi/PAPERS/jfit.pdf>. Author publication record: <https://sites.google.com/uniroma1.it/gianni-franceschinis-homepage/home-page/biblio>.

Read: model/introduction, §2.1 pair encoding, §3.4, §4's block-interchange/layout discussion and Theorem 2's final cost assembly; not a line-by-line reproof of every maintenance lemma. Theorem 2 gives logarithmic search and amortized logarithmic update time. The model stores distinct atomic comparable keys in a contiguous prefix and permits constant auxiliary bookkeeping. A pair's relative order stores one bit; larger permutations encode internal routing information. The paper explicitly accounts for in-place block interchange and rebuilding.

**Mapping:** using ordering to encode metadata is prior art. These keys remain fully visible; our home is erased from each record, the live prefix becomes fixed slots with holes, and the exact movement cap is stronger. Their pair-bit primitive also requires distinguishable ordered keys: equal residues provide no visible ordering bit. A swap of two live records costs two survivor relocations here.

### S2. Constant modifications already have a separate literature

Gianni Franceschini and J. Ian Munro, **Implicit Dictionaries with O(1) Modifications per Update and Fast Search**, SODA 2006, 404–413, DOI `10.1145/1109557.1109603`.

Primary author abstract: <https://iris.uniroma1.it/handle/11573/58689>. Publication confirmed by the author bibliography linked in S1.

Read: the institutionally hosted author abstract, retrieved through search indexing. The original ACM PDF and repository page returned HTTP 403; **the proof and exact achieved time bound were not read**. The abstract separates total update work from exchanges, permits constant logarithmic-bit auxiliary integers, and states that the conjectured polynomial search penalty from only constant exchanges is false.

**Mapping:** it is unsafe to infer a computational lower bound from a relocation count alone. Conversely, constant exchanges do not certify constant total work or our exact one-survivor budget. Do not cite this paper as a construction for the present model, or supply an unverified exact time exponent. The older Borodin–Fich–Meyer auf der Heide–Upfal–Wigderson tradeoff was located but its scanned original could not be downloaded; no numerical consequence from that theorem is used here.

### S3. Rewrite codes already allow inactive states and multiple layouts

Anxiao Jiang, Robert Mateescu, Moshe Schwartz, and Jehoshua Bruck, **Rank Modulation for Flash Memories**, *IEEE Transactions on Information Theory* 55(6), 2659–2673 (2009), DOI `10.1109/TIT.2009.2018336`.

Primary paper: <https://www.paradise.caltech.edu/~mateescu/papers/rank_modulation_journal09.pdf>.

Read: introduction and §IV in full, including Definitions 12–14, Lemmas 15–16, Construction 18 and Theorem 19; original PDF pages 2666–2667 were rendered and visually checked. The model explicitly chooses `W_n subset S_n`, a decoder, and an update function. Multiple permutations may represent one message. For push-to-top distance, the reachable radius-`r` ball has `n!/(n-r)!` states. Thus the least `r` making this number at least the message alphabet size lower-bounds worst-case rewrite cost; prefix classes attain it.

**Mapping:** this is direct prior art for the abstract representation/rewriting framework. Its push-to-top cost is not physical-position Hamming movement. Its prefix construction keeps a fixed set of cells, rather than accepting arbitrary key insertions/deletions with identity-preserving payloads. Neither the numerical ball bound nor optimality transfers unchanged.

### S4. Dominating sets, overlap counting and small coset codes are established

Eyal En Gad, Anxiao Jiang, and Jehoshua Bruck, **Compressed Encoding for Rank Modulation**, ISIT 2011.

Primary paper: <https://people.engr.tamu.edu/ajiang/ISIT2011_Compressed.pdf>; preprint record: <https://arxiv.org/abs/1108.2741>.

Read: §§II–III, including Theorems 1–4, the complete overlap-counting argument, and both small coset constructions. Original page 852 was visually checked. The cost is

`C(u -> v) = max_i (v^{-1}(i) - u^{-1}(i))`.

Its balls have `r! (r+1)^(n-r)` states. Under **full assignment**, message classes are dominating sets. Six cosets of a cyclic order-four subgroup partition `S_4` into dominating sets of four states. In the `n>=3` regime of its prefix argument, Theorem 4 proves each dominating set has size at least `n!/(3*2^(n-3))`, using forced overlap between dominated prefixes.

**Mapping:** small permutation-group formulas and stronger-than-volume counting have clear precedent. The cost bounds maximum rank drop, not record movement; full assignment differs from our allowed inactive states; and destination messages are unrestricted rather than operation-labelled. The overlap-proof strategy is useful only after rebuilding its neighborhoods for our exact model.

### S5. Multiplicity and non-full codebooks also predate this project

Eyal En Gad, Eitan Yaakobi, Anxiao Jiang, and Jehoshua Bruck, **Rank-Modulation Rewrite Coding for Flash Memories**, *IEEE Transactions on Information Theory* 61(8), 4209–4226 (2015), DOI `10.1109/TIT.2015.2442579`.

Primary author manuscript: <https://www.paradise.caltech.edu/papers/etr117.pdf>. Publication record: <https://authors.library.caltech.edu/records/5e76c-xe789>.

Read: the model, Lemma 3, Definition 4, and the ball-count proof in Lemma 5/Proposition 6. Its codebook can be a subset of multipermutations; each target message must have a reachable representative from every used state. The bounded cost is an asymmetric maximum rank difference. This directly rules out a novelty claim based merely on allowing repeated symbols or several representatives.

**Mapping:** fixed multiplicities of ranks assigned to labelled memory cells do not by themselves implement arbitrary additions/deletions of exact `(q,h)` identities with immutable literal residues. Their cost and cell programming operations differ. Its later efficient encoding constructions were not audited here, and no rate or runtime guarantee from them is imported.

### S6. Hypercube embeddings in permutation Cayley graphs are established

Shahram Latifi and Pradip K. Srimani, **Transposition Networks as a Class of Fault-Tolerant Robust Networks**, Colorado State technical report CS-95-104 (1995).

Primary report: <https://www.cs.colostate.edu/TechReports/Reports/1995/tr95-104.pdf>.

Read: graph definitions, §4.4 and Theorem 4.10's induction in the extracted primary text. The theorem gives a dilation-one embedding of `Q_(n-1)` into the graph on `S_n` generated by all transpositions. The proof joins two lower-dimensional copies and checks consistency around four-cycles. Diagram-dependent details were not independently reverified.

**Mapping:** cube-to-permutation embeddings and recursive generator assignments are prior art. This theorem does not enforce that changing home coordinate `q` uses a relative permutation involving `q`, nor common decoded deletion faces, duplicate residues, lower occupancies, or rank-equivariant closure. It supplies no direct construction for the audited model.

### S7. Deletion codes offer a useful metric warning, not update closure

Shuche Wang, The Nguyen, Yeow Meng Chee, and Van Khu Vu, **Permutation and Multi-permutation Codes Correcting Multiple Deletions**.

Primary version: <https://arxiv.org/html/2406.16656v2> (2024-12-10).

Read: definitions of deletion/translocation metrics, §IV's successor-map injection and Theorem 2 proof, and the multipermutation discussion. The map appends a sentinel and encodes each symbol's successor in the resulting cycle. One translocation changes three successor entries, yielding `d_H(f(pi),f(sigma)) <= 3 d_U(pi,sigma)`.

**Mapping:** a useful exact change-of-representation argument, but storing successors would change literal residue fields and introduce a different representation. Deletion correction recovers the original message after an error; online deletion intentionally changes the logical state. The static disjoint-error-ball condition does not imply our closure condition. Equal-symbol occurrences cannot substitute for hidden exact-identity tracking of opaque payloads.

### S8. A 2026 partial-permutation result still has the wrong operations

**Correcting Tail Deletions in Rank Modulated Composite Encoding for Data Storage in DNA**, Cohen, Yaakobi and Yakhini, arXiv `2605.19148v1`.

Primary version: <https://arxiv.org/html/2605.19148v1>. The record identifies a May 2026 submission; the rendered title page gives an August 2026 document date. Both precede this audit; cite the version explicitly.

Read: model, Theorems 1–4, Theorem 5's level-selection/counting proof, and Lemma 1's construction. Partial permutations have distinct symbols, and the errors remove or add a tail. The detection construction selects lengths spaced by `t+1`; its proof covers the state space by deletion chains, with at most one chosen codeword in each short chain.

**Mapping:** layer/chain counting is potentially useful proof machinery. The actual code excludes many occupancies and addresses tail errors, so it cannot meet arbitrary-slot online deletion and all-occupancy closure. This is a preprint, not independently certified here. Apparent typographical inconsistencies in the HTML mean no further numerical bound from this paper is relied on.

### S9. 2026 difference-encoded dictionaries require another representation

Guy E. Blelloch, Yang Hu, William Kuszmaul, Jingxun Liang, and Renfei Zhou, **Optimal Time-Space Tradeoff for Dynamic Difference-Encoded Dictionaries**, arXiv `2608.06077v1`, 2026-08-06.

Primary version: <https://arxiv.org/html/2608.06077v1>.

Read: introduction, exact Theorem 1.1 and its parameter/space terms, and proof organization; not the full upper/lower-bound proofs. In word RAM with `w=Theta(log U)`, the stated expected amortized operation cost is `O(log(1/epsilon)/log log(1/epsilon))`. The actual theorem includes `gap(S)(1+O(epsilon))`, an `O(|S| log(gap(S)/|S|))` term, and **`O(U^delta)`** auxiliary space. The parameter regime is specified in that theorem.

**Mapping:** numeric gaps, compressed data and auxiliary structures are allowed; our immutable-residue arrangement does not receive those resources. Increasing relabelings can change numeric gaps while preserving ranks. This is an adjacent 2026 preprint, not a direct rank-equivariant construction or independently verified theorem in this audit.

### S10. 2026 entropy arrays and quotient filters retain necessary controls

Guy E. Blelloch, Yang Hu, William Kuszmaul, Tianxiao Li, and Renfei Zhou, **Dynamic Entropy-Encoded Arrays in O(1) Time with Nearly Optimal Space**, arXiv `2608.06066v1`, 2026-08-06.

Primary version: <https://arxiv.org/html/2608.06066v1>.

Read: Theorem 1.1, model/guarantee qualifiers, and §8.3's quotient-filter algorithm, metadata and grouping transformation. The main array theorem uses a virtual-memory model and randomized high-probability time/space guarantees. The quotient-filter application stores remainders plus occupancy/run/home information, performs ordered probing with possible shifts, and entropy-encodes groups of those fields. It provides approximate membership, not exact arbitrary-key/value semantics.

**Mapping:** recovering part of a hash from placement and contextual metadata is existing practice. The construction keeps that metadata, changes the storage representation and does not enforce a worst-case one-survivor relocation cap. Its reported efficiency is no exemption from accounting for our decoder reads, policy tables and collision resolution. The full preprint proof was not independently audited.

## 3. Exact separations that prevent false transfers

These are elementary model checks, not novelty claims.

**Rank cost can hide many physical moves.** Set `u=[1,2,3,4]` and `v=[4,1,2,3]`. The cost in S4 is one: symbols 1,2,3 each drop one rank and symbol 4 rises three. All four symbols change their fixed physical position. It is also one push-to-top operation in S3. Interpreting the permutation as literal slot contents therefore changes the charged resource.

**Ulam cost can hide many physical moves.** `[1,2,...,m] -> [2,3,...,m,1]` is one translocation, while all `m` physical slot identities move. A local update to a successor representation does not make this a local update to the original physical array.

**Unlabelled generator edges are insufficient.** If home coordinate `q=0` changes, a full-layout relative transposition `(1 2)` cannot be factored through one common deletion face using at most one survivor move on each side. Its support omits 0; the permitted nonidentity two-step relation has support including 0. A generic cube embedding can use such an edge and still fail our requested operation. A Gray path additionally services only its path successors, not every legal next request.

**Packing and online closure are different quantifiers.** Error correction chooses distant codewords so corrupted observations identify an old message. Here every selected state must permit every applicable next operation, and the result must itself remain in the selected family. A large static code or a high-rate full-occupancy code need not admit even one lower-occupancy face.

**A decoder cannot silently gain an identity channel.** Sorting equal-residue occurrences by their value, address, allocation order or an extra tag changes the model. Their physical identities must be tracked while testing transitions even if those identities are absent from the visible pattern.

## 4. Useful proof tools that transfer without granting new resources

The transferable material is chiefly the **proof organization**, not the papers' numerical theorems.

### 4.1 Operation-labelled reachability and conflict counting

For each exact source `s` and legal request `o`, construct the actual candidate set `N_o(s)` using the specified survivor budget. Closure is `A intersect N_o(s) != empty` for every activated source. Visible conflicts are imposed across the entire family, including equal-residue cases. This is an instance of established rewriting/constraint ideas, with a stricter labelled transition relation.

For a fixed source, take requests with pairwise different logical outputs. Their visible target representatives must be distinct. Consequently, every subset `J` of those requests must satisfy the necessary inequality

`|union_(o in J) F(N_o(s))| >= |J|`.

This is the ordinary system-of-distinct-representatives counting condition. It is generally weaker than full feasibility, because all active sources must share one decoder and remain closed. Rank equivariance imposes further identifications. S4's forced-overlap proof suggests examining such intersections instead of using only raw degree counts. Every cut must be justified on the actual model; the constants from its flash graph are unavailable here.

### 4.2 Simple local counts as audits, not a solution

From occupancy `n`, after a specified deletion there are `m-n+1` holes. A transition can leave every survivor in place, or select one of `n-1` survivors and move it to a hole. Thus there are at most

`1 + (n-1)(m-n+1)`

raw exact endpoint layouts before decoder conflicts and normalization. This is a small direct enumeration identity useful for checking transition-generation completeness; it does not count computation time or guarantee a decoder.

For full occupancy with distinct visible residues, the `2^m` home assignments require at least `2^m` distinguishable visible permutations, while only `m!` exist. Hence `m! >= 2^m` is necessary; capacities 1–3 already fail that static condition. Capacity four passes only this elementary hurdle. Neither this count nor the team's Hamming/run-length cuts should be represented as a new general information-theoretic theorem.

### 4.3 What has not been obtained

No cited paper currently supplies an exact construction for the entire family, a full impossibility proof, a computationally efficient decoder/encoder under these restrictions, or an engine-level performance gain. A complete finite witness would establish a finite feasibility statement only after independent transition/decoder checking. A finite refutation would have the scope of its stated model and equivariance assumptions. The current full-occupancy permutation relaxation has additional closure obligations even if its algebra is correct.

## 5. Production mapping and cost gate

These are requirements for an eventual experiment, not claims that a positive or negative performance result has already been obtained.

Frozen source check: [`src/store.rs` at `5fc11dd75f7d51daad150d85bee7c238cb87e671`](https://github.com/nazozero/nazo-state/blob/5fc11dd75f7d51daad150d85bee7c238cb87e671/src/store.rs) stores `Record<K,V> { hash: u64, key: K, value: V, expires_at: Option<Instant> }`. Its `Store` methods require `K: Eq + Hash`; prepared reads use exact equality under the shard read lock. There is **no separate home-bit field in this record**. The finite model has not established that the baseline's cached 64-bit hash can be removed. Erasing one logical bit while leaving a residue in a `u64` does not itself reduce its eight-byte storage.

| Dimension | Required accounting before integration |
|---|---|
| Generic key identity | The baseline accepts generic `K: Eq + Hash`; it does not require `Ord`. The finite model starts with ordered numeric `q` and a one-bit `h`. Specify the map from an arbitrary key to bucket, residue and home, preserve enough information for exact equality/recovery, and handle collisions. A fingerprint pair `(q,h)` is not automatically an exact generic key. Include extra key storage and equality/hash work. |
| Saving limit and control | Four home bits per four-slot bucket are **four bits**, not four bytes or four words. For `B` such buckets, a contiguous plane costs `ceil(4B/8)=ceil(B/2)` bytes; a simple one-byte control per bucket costs `B` bytes. Existing spare control bits could cost still less incremental space. Compare against these controls with the same payload layout. A padded per-entry field is not an adequate sole baseline. |
| Representation and lookup | Charge all residue loads/comparisons used to normalize ranks and decode homes, branch/policy work, encoder choices, instruction footprint and read-only tables. A shared policy table is not per-bucket mutable metadata, but its memory and cache costs remain real. Do not assume a constant-size mathematical decoder is cheap. |
| Record moves and payload size | `d=1` counts final survivor position changes, not bytes copied, transient moves, destructor work or allocations. Inline opaque `V` may be large. `Box<V>` can make relocation shallow and preserve the payload address, but adds allocation/indirection; compare with the same boxed representation in the control. A record-movement bound does not prove Zero-Copy. |
| Publication and borrowed reads | Intermediate layouts during a multi-write transition can be undecodable. Readers need a justified completed-operation view and the same lifetime/isolation guarantees as the control. Include whatever locking, publication, reclamation or validated-read mechanism is required; a static decoder is not a concurrent protocol. |
| Lifecycle and persistence | Growth, rehashing, deletion/drop, panic behavior, transaction rollback and durable publication must preserve exact identities and decoder validity. Their work is outside the finite local movement theorem until explicitly included. |
| Fair outcome criterion | First show exact common semantics, then quantify complete resident bytes and isolated-hardware CPU/memory costs versus the packed control. One logical bit removed does not itself justify an eight-byte alignment saving. A cache-boundary benefit is possible only for demonstrated layouts/workloads, and a universal no-benefit claim is equally unsupported. |

The near-term scientific value may be a clean finite information/movement result. Its practical gain ceiling is modest relative to a packed-bit control unless a further verified structural benefit appears. That is a reason to apply the gate before engine work, not to alter the mathematical model to manufacture a win.

## 6. Evidence and recovery notes

The source search covered the named frameworks and targeted 2026 updates through this audit date. It was not an exhaustive bibliography or patent/priority clearance. No Lean formalization for these coding constructions was inspected; mathematical scope here rests on the listed primary passages and explicit local deductions. Mature journal status is distinguished from preprint claims and from the SODA 2006 full-text access gap.

Downloaded originals and versioned HTML, their URLs and SHA-256 hashes are listed in the companion `rank-prior-art-source-manifest.json`. The original 2009 and 2011 mathematical pages were rendered locally because ordinary PDF text extraction dropped symbols. The 1995 diagram-dependent embedding is recorded with its limited read extent. All sources and this report remain outside the repository for the root researcher to integrate and checkpoint.

Concrete next action: finish the independent finite-model review and retain its precise feasibility/refutation scope; apply operation-specific counting cuts only when separately proved; if a full witness survives, require an explicit generic-key embedding and a costed packed-bitplane comparison before implementation. No new broad algorithm or hardware advantage is claimed by this audit.


### Integration note

This report and the source/version/hash/read-extent manifest are persisted with
this research branch. Public source URLs are the recovery locators. Local source
copies were inspected by the reviewer; full third-party papers are not bundled
in this repository. The source manifest is `sources/origin-prior-art-manifest.json`.
All conclusions retain the read-extent and access gaps stated above. This is a
bounded prior-art audit, not a novelty clearance.
