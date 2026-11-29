# Nazo-State round 2: algorithms and representation source audit

Audit date: **2026-11-29 UTC**. Scope: public research literature, not Nazo-State implementation or other researchers' candidates. No Nazo-State issues, research branches, or contemporaneous candidate results were read. This is a literature and model-boundary audit, not a claim of a new algorithm or a completed implementation review.

## 1. Evidence policy and findings that change the research direction

“Read” below means the original theorem statement, model definitions, and identified construction/proof sections were inspected. It does **not** mean that every proof was independently re-proved. Published proceedings, an author's preprint, an author's benchmark, a mechanized proof, and a new deduction in this note are distinct evidence classes. No linked Lean/formal checker for the principal data-structure papers was located in this audit; that is a search result, not proof that none exists. Conference acceptance independently verifies venue status, not every theorem or implementation. No paper's empirical performance was reproduced.

The strongest direct mathematics-to-storage bridge found is Ce Jin's allocator: a sunflower theorem creates disjoint equal-sum bundles, which permit substitutions among heterogeneous objects. Its polylogarithmic bound measures **bytes moved relative to the update**, and the paper explicitly leaves a time-efficient construction open. This is a valuable proof method and a serious warning against translating a nonconstructive combinatorial result directly into CPU speed.

The latest open-addressing results expose three materially different models: insertion-only tables can use subtree fullness certificates; fully dynamic tables can use correlated choices under an oblivious sequence; non-oblivious tables can encode metadata in key permutations. None independently establishes the requirements of a concurrent persistent state engine. Tiny-pointer tables provide the closest practical representation evidence, but their pointer decoding requires an external identifier and their published benchmark has narrow key/value and workload semantics.

The supplementary moment-certificate investigation in section 6 finds substantial old prior art. Any deadline experiment should be classified as a **transfer/falsification control**, with no originality claim.

## 2. Original papers: assumptions, mathematical tools, and migration boundaries

### A1. Memory Reallocation with Polylogarithmic Overhead — Ce Jin

**Source/version:** [arXiv:2602.15417v1](https://arxiv.org/html/2602.15417v1), submitted 2026-02-17. [Official STOC 2026 program](https://acm-stoc.org/stoc2026/stoc26-program.html). Read Theorems 1.1–1.4, overview, Lemmas 3.1–3.4 including the equal-sum construction, and §6.

At live load at most \(1-\epsilon\), a randomized resizable contiguous allocator has worst-case expected **movement** overhead \(O(\log^4(1/\epsilon)(\log\log(1/\epsilon))^2)\), against an oblivious adversary. Update cost is the bytes moved divided by the updated object's size, plus one. The proof groups equal-sum subsets using a sunflower, removes its common core to obtain disjoint bundles, rounds sizes, and rebuilds across scales. Equal sums make bundles interchangeable.

The construction is not established as comparably time-efficient: §6 explicitly discusses the costly combinatorial search. It only suggests a subpolynomial CPU overhead through a newer constructive subset-sum result. Expected movement also does not imply a high-probability polylogarithmic tail; the paper proves a squared-overhead obstruction. Native borrowed values cannot be relocated freely. **Transfer:** study constructive restricted-size bundling or its adversarial additive counterexamples; do not promise runtime from movement alone.

### A2. Succinct and Fast Tiny Pointer Hash Tables — Tang, Mai, Kuszmaul, Conway

**Sources:** [PVLDB 19(9), 2168–2182, 2026, original PDF](https://www.vldb.org/pvldb/vol19/p2168-tang.pdf), DOI [10.14778/3819518.3819542](https://doi.org/10.14778/3819518.3819542); [author artifact](https://github.com/Xilinion/TinyPtr). Read allocator interface, quotienting construction, and experimental protocol.

A one-byte tiny pointer is contextual: `allocate(k)` returns `p`, and dereference/free require the same unique active identifier `k`. Objects have fixed size; general variable-sized objects require an additional representation. One-round Feistel quotienting retains enough information to reconstruct the key; this is exact compression, not fingerprint-only equality. Two-choice allocation, cache layouts, and incremental resizing are already prior art.

Authors report high throughput/space efficiency, not reproduced here. Their main protocol uses 64-bit keys and values, 64M tuples, 16 threads, a Xeon Silver 4314, 128 GiB, and single-NUMA runs. Workloads labelled A/B use reads and **inserts**, not ordinary overwrite updates. The full artifact requests AVX-512/AVX2/POPCNT and substantial RAM/storage. These facts prevent extrapolation to arbitrary Rust keys, expiration renewal, stable borrows, transactions, or crash recovery. The reported raw-payload/total-space ratio can exceed 100% because keys are compressed.

### A3. Incremental Open Addressing Has No Time-Space Tradeoff — Farach-Colton, Krapivin, Kuszmaul

**Source/version:** [arXiv:2611.04186v1](https://arxiv.org/html/2611.04186v1), 2026-11-03; preprint. Read definitions, principal theorems, tree invariant, insertion epochs, and negative-query discussion.

For fixed-capacity **insertion-only** open addressing, with reordering, insertions and successful/unsuccessful queries take \(O(1)\) worst-case **expected** time even at full occupancy. A stable warm-up construction has a weaker worst-per-key query guarantee. The important proof object is a binary subtree filled bottom-up: inspecting its occupied root can certify the entire subtree full. Geometric insertion epochs and carefully selected victim swaps spread late-insertion costs; implicit bits help certify absence.

There is no theorem here for arbitrary deletions, TTL renewal, resizing, concurrency, or persistent transactions. “Worst-case expected” is not deterministic constant latency. The transferable research method is to identify a large logical condition witnessed by one locally maintained cell. The specific subtree certificate and its fill schedule must not be renamed as a new invention.

### A4. Optimal Worst-Case Open Addressing: Braided Cuckoo Hashing — Krapivin, Kuszmaul

**Source/version:** [arXiv:2610.33229v1](https://arxiv.org/html/2610.33229v1), 2026-10-23; preprint. Read Theorem 1.1, model, high-load construction, and proof organization.

For \(n^{-1/4}\le\epsilon\le1/2\), using \((1+\epsilon)n\) slots plus \(O(\log n)\) metadata words, every insertion/deletion succeeds in \(O(\log(1/\epsilon))\) worst-case time on a high-probability event for an **oblivious polynomial-length** update sequence with at most \(n\) live keys. Queries have the same asymptotic bound. Choices are deliberately correlated: conditioned on one bin, the second has few options. Layered pullback chains transport holes; history independence controls dependencies; concentration and deamortization finish the proof.

This is not an adaptive-adversary or infinite-sequence guarantee. It permits relocation and starts from a specified capacity. The update lower bound is only \(\Omega(\log(1/\epsilon)/\log\log(1/\epsilon))\), so a logarithmic factor remains unresolved. Cache-line traffic, hash computation, and atomic publication are additional obligations.

### A5. Dynamic Entropy-Encoded Arrays in O(1) Time with Nearly Optimal Space — Blelloch, Hu, Kuszmaul, Li, Zhou

**Source/version:** [arXiv:2608.06066v1](https://arxiv.org/html/2608.06066v1), 2026-08-06; author metadata reports FOCS 2026. Read main theorem, model, block/chunk construction, and alphabet handling.

For a fixed indexed array, \(H=\sum_\sigma f_\sigma\log(n/f_\sigma)\), with \(m\) occurring symbols, space is
\[
\log\binom{|\Sigma|}{m}+\left(1+O\left(\frac{\log\log n}{\log n}\right)\right)H+\frac{n}{\operatorname{polylog}n}.
\]
Updates and reads take worst-case \(O(1)\) time with high probability in the specified word-RAM/virtual-memory setting. Entropy-sized blocks, tiny table-decodable subblocks, shallow chunk trees, and distribution adaptation are central.

Fixed-index access is weaker than dynamic arbitrary-key membership. A migration must count translation, precomputed tables, rebuilding, and finite-word instruction costs. Low empirical entropy of metadata is a hypothesis to measure, not guaranteed by this theorem. Decoding a short metadata block can preserve lazy payload reads; it does not make all accesses zero-copy or costless.

### A6. Optimal Time-Space Tradeoff for Dynamic Difference-Encoded Dictionaries — Blelloch, Hu, Kuszmaul, Liang, Zhou

**Source/version:** [arXiv:2608.06077v1](https://arxiv.org/html/2608.06077v1), 2026-08-06; preprint. Author page reports SODA 2027, not independently checked here. Read theorem, distributor interface, buffering, and lower-bound hypotheses.

For \(n=U^{1-\Theta(1)}\), define
\[
\operatorname{gap}(S)=\sum_{i=2}^{n}\left(\lceil\log(x_i-x_{i-1}+1)\rceil+1\right).
\]
Space is \((1+O(\epsilon))\operatorname{gap}(S)+O(n\log(\operatorname{gap}(S)/n))\); expected amortized time is \(O(\log(1/\epsilon)/\log\log(1/\epsilon))\). This is a set membership structure. A compact distributor need only route present keys correctly; an exact chunk check handles absent keys. Buffered predecessor work avoids repeated full ordered work.

Input numeric clustering matters; hashing arbitrary keys destroys that locality. Worst-case latency is not established by amortization, and rare fallback rebuilding must remain accounted for. The static lower bound additionally restricts universe and \(\epsilon\); it is not universal. Adding payloads, deadlines, concurrency, and persistence is separate work.

### A7. Succinct Dynamic Rank/Select: Bypassing the Tree-Structure Bottleneck — Kuszmaul, Liang, Zhou

**Source/version:** [arXiv:2510.19175v1](https://arxiv.org/html/2510.19175v1), 2025-10-22; [SODA 2026 DOI](https://doi.org/10.1137/1.9781611978971.138). Read main bounds and compressed-treap construction.

An ordered dictionary supports expected rank/select and amortized expected updates in \(O(1+\log n/\log w)\), where \(w=\Theta(\log U)\), with
\[
\log\binom Un+O\left(\frac{wn}{2^{(\log n/\log w)^{1/3}}}\right)+\operatorname{polylog}U
\]
bits. A history-independent, tabulation-weighted treap lets key information also determine topology. Recursive random-variable encoding, adapters, and spillovers reduce structural redundancy.

The small building block with only \(O(w)\) redundancy has polylogarithmic operations, a shared polynomial-size precomputed table, and temporary \(O(nw)\) bits. Quoting only its redundancy would misrepresent the result. “The data encodes the index topology” is already known prior art; any new contribution needs a different invariant or a demonstrably better finite regime.

### A8. Achieving Optimal Redundancy for Small Dynamic Rank/Select Dictionaries — Gabriel Marques Domingues

**Source/version:** [arXiv:2610.01853v2](https://arxiv.org/html/2610.01853v2), 2026-10-01, revised 2026-11-01; preprint. Read main upper/lower bounds and model.

In a multiplication word-RAM, a deterministic dictionary uses \(\lceil\log\binom un\rceil+O(n\log^{(k)}w)\) bits and worst-case \(O(k+\log_w n)\) operations for \(1\le k\le\log^*w\). Optimality covers the stated small-set regime \(n=w^{O(1)}\), \(\log u=\Theta(w)\), and additional lower bounds cover large universes. Cardinality reduction and compact small dictionaries are the relevant mechanisms.

Iterated logarithms at a finite 64-bit word size are tiny; constants and actual instruction sequences are decisive. This does not establish an arbitrarily large exact state store with zero redundancy. The paper also identifies remaining worst-case tradeoff questions for sublinear redundancy.

### A9. Space-Efficient Lock-Free Linear-Probing Hash Table — Attiya, Oshman, Schiller

**Source:** [DISC 2026 original paper](https://drops.dagstuhl.de/storage/00lipics/lipics-vol397-disc2026/LIPIcs.DISC.2026.26/LIPIcs.DISC.2026.26.pdf), [DOI](https://doi.org/10.4230/LIPIcs.DISC.2026.26); full version arXiv:2606.17315. Read model, algorithms, theorem restrictions.

The structure is a linearizable **set** with lock-free updates and wait-free lookup. It reuses tombstones through tentative copies and priority by earlier probe position. Metadata is constant bits per cell with LL/SC, or \(\min(\log m,\log P)+O(1)\) bits with CAS, in addition to the key.

Expected amortized \(O(x^2+c)\) requires at most \((1-1/x)m\) total insertions, no overlapping insertions of the same key, and contention at most \(c\). These assumptions restrict the time theorem, not its general correctness. An insertion may return ABORT; full-table rebuilding is external. Key plus metadata may exceed a 64-bit atomic word. Payload reclamation, multi-key isolation, and crash recovery are unproved additional layers.

### A10. Fast Concurrent Primitives Despite Contention — Bender et al.

**Source/version:** [arXiv:2604.14530v1](https://arxiv.org/html/2604.14530v1), 2026-04-16; author publication list reports SPAA 2026. Read model, principal primitives, composition, and lower-bound discussion; experimental section was not independently reproduced.

In the **stochastic CRQW** model, reads may proceed concurrently while operations at a cell queue. Linearizable wait-free read/write and lock-free CAS constructions obtain \(O(\log P)\) high-probability latency with constant hardware-register count and additional word bits. Composition costs \(O(T\log P)\); related lower bounds depend on memory and latency parameters. Stochastic scheduling and randomized control, not arbitrary adversarial scheduling, drive the proof.

This gives a way to reason about contention as an explicit resource. It does not turn a single shared counter into zero-cost physical serialization. Actual cache-coherence, atomic width, and progress assumptions must match before importing the bound.

### A11. Optimal Non-Oblivious Open Addressing — Bender, Kuszmaul, Zhou

**Source/version:** [arXiv:2503.13628v1](https://arxiv.org/html/2503.13628v1), 2025-03-17; STOC 2025. Read model and partner-hashing overview/construction.

Dynamic storage of \(n\) keys in exactly \(n\) raw key slots can support constant-time operations with high probability when queries are **non-oblivious**, adapting their probes to encountered contents. Partner hashing stores virtual metadata in permutations of keys. The \(n!\) possible permutations encode \(\Theta(n\log n)\) bits.

This does not contradict succinct-dictionary lower bounds: raw key slots already have substantial redundant information relative to an unordered set's information minimum. “No metadata bytes” also does not imply no metadata reads, swaps, or writes. Relocation and decoding depend on representation; stable zero-copy borrows, atomic updates, and durability require additional proofs. Permutation-encoded metadata is established prior art.

### A12. Optimal Bounds for Open Addressing Without Reordering — Farach-Colton, Krapivin, Kuszmaul

**Source/version:** [arXiv:2501.02305v2](https://arxiv.org/html/2501.02305v2), 2025-01-04, revised 2025-02-28. Read principal elastic/funnel theorems and algorithm overview.

For fixed-array insertion-only storage at load \(1-\delta\), elastic hashing separates insertion work from final placement: successful queries have constant amortized expected cost, while worst expected query/insertion cost is \(O(\log(1/\delta))\). Funnel hashing's greedy constraints give different \(\log^2(1/\delta)\) and maximum-probe bounds with a stated range of \(\delta\). Non-greedy insertion can inspect beyond a future storage location.

These are existing constructions, not candidate originals. They cannot be compared with a deleting, resizing, TTL-enabled engine after simply dropping those operations. The November 2026 incremental result further changes the best insertion-only comparison. Always state which form of expected, amortized, and maximum cost is measured.

### A13. Quadratic Probing Revisited: Smoothed Analysis and the Fall of Robin Hood — Hu et al.

**Source/version:** [arXiv:2607.13247v1](https://arxiv.org/html/2607.13247v1), 2026-07-14; preprint. Read smoothed model and principal comparison.

Each key's randomized sequence includes offset \(j\) independently with probability \(1/\sqrt j\). In this smoothed model, anti-Robin-Hood insertion can give expected query \(\Theta(\log(1/\epsilon))\), whereas Robin Hood gives \(\Theta(\epsilon^{-1/2})\). Local concentration and negative feedback explain why intuitive equalization can be harmful. The probabilistic method also supplies good fixed offset variants.

This is not a proof about every literal quadratic/triangular probe sequence or SwissTable's SIMD groups. Its immediate value is methodological: analyze the feedback induced by an invariant instead of assuming that equalized displacement improves all workloads. No state-engine speedup follows without matching the probe model and constants.

### A14. Quadratic Probing Insertions Are ε^{−(1+o(1))} Time — Hu et al.

**Source/version:** [arXiv:2608.28512v2](https://arxiv.org/html/2608.28512v2), 2026-08-28, revised 2026-09-14; preprint. Read main theorem and its parameter restrictions.

For **prime** table size \(n\), \(1>\epsilon>1/\sqrt{\log n}\), the \(((1-\epsilon)n+1)\)-st insertion into quadratic probing has expected cost \(\epsilon^{-(1+o(1))}\). The result analyzes an established algorithm; it does not introduce a faster implementation. Removing the prime-size or \(\epsilon\)-range hypotheses would overstate it. Finite practical tables may fall outside the asymptotic regime used for the bound.

### A15. Resizable Retrieval — Kuszmaul, Putterman, Xu, Zhou, Zhou

**Source/version:** [arXiv:2606.15944v1](https://arxiv.org/html/2606.15944v1), 2026-06-14; preprint. Read retrieval interface, space theorem, and resizing overview.

Retrieval may return **anything for an absent key**; insert assumes absence and delete assumes presence. Under the paper's universe/value-size assumptions, storage is \(nv+O(n\log\log(U/n)+n\log^{(k)}n)+U^\eta\), with \(O(k)\) high-probability time for constant \(k\). Variable fingerprints and a “midyard” handle new collisions during shrinking without retaining every full key.

Such a representation may store information addressed by independently validated live handles. It cannot directly replace an exact dictionary or infer absence. The random hash description and resizing cost are part of the space theorem. A small-object allocation corollary does not establish stable native pointers for arbitrary-size objects.

### A16. Tight Bounds for Memory Allocation With and Without Request Fragmentation — Bender et al.

**Source/version:** [arXiv:2608.28462v1](https://arxiv.org/html/2608.28462v1), 2026-08-28 version. Read model and introductory upper/lower bounds.

Nonrelocating contiguous allocation has a logarithmic high-water-space obstruction. Allowing aggregate fragmentation changes the problem: with known maximum-memory upper bound \(\overline M\), a budget of \(k\) fragments per maximum simultaneous request count yields \(\Theta(\log_k\log\overline M)\) competitiveness for \(k\ge2\); the near-one regime has a different bound. The lower bounds also address randomization.

The gain comes from changing the contiguity interface, not defeating the same lower bound. Fragmentation requires indirection or page mapping; it does not preserve a native contiguous slice for free. Competitive memory consumption is not allocator CPU latency. This is useful for identifying exactly which representation restriction blocks a redesign.

## 3. Foundational boundaries that prevent false “breakthroughs”

**Dynamic succinct lower bounds.** [Li, Liang, Yu, Zhou, arXiv:2306.02253v3 / FOCS 2023](https://arxiv.org/html/2306.02253v3) proves tradeoffs in specified cell-probe regimes. For \(U=n^{1+\Theta(1)}\), \(w=\Theta(\log U)\), redundancy \(O(n\log^{(k)}n)\) entails \(\Omega(k)\) expected operations; sublinear redundancy \(R<n\) entails \(\Omega(\log(n/R))\). Key-value variants strengthen update bounds under further \(U,V\) assumptions. Information-transfer trees and communication/entropy arguments are proof tools. Do not extend these hypotheses to every universe, or confuse raw-slot fullness with information-optimal encoding.

**Rainbow hashing is a 2024 result.** [Bender, Kuszmaul, Zhou, Tight Bounds for Classical Open Addressing, arXiv:2409.11280v1](https://arxiv.org/html/2409.11280v1), [FOCS 2024 DOI](https://doi.org/10.1109/FOCS61266.2024.00047). Read model and rainbow-cell construction. Expected queries are \(O(1)\), updates \(O(\log\log(1/\epsilon))\), including dynamic resizing. Recursive colors and a sampling trick move holes between dense buffers; relative key order stores a failure indicator. The model grants access to a fully random hash function without charging its representation. Reordering is allowed. A building block's constant-time paired update assumes the deleted key's position is already known and has expensive queries; only the full recursive construction attains the headline bounds. It is a relevant baseline and source of proof ideas, not a 2026 discovery. It should not be conflated with either stable insertion-only elastic hashing or adaptive-query partner hashing.

**Tiny-pointer foundation.** [Bender et al., Tiny Pointers, TALG 2025, DOI 10.1145/3700594](https://doi.org/10.1145/3700594), [preprint first posted in 2021](https://arxiv.org/abs/2111.12800), supplies contextual pointer compression. A fixed-length guarantee is \(\Theta(\log\log\log n+\log\delta^{-1})\) bits; variable-length expected size is \(\Theta(\log\delta^{-1})\), with stated failure/load assumptions. A 2025 journal date is not a 2025 invention. The 2026 practical paper should not be used to erase identifier/context costs.

**Elementary counting deductions in this audit.** These are not claimed new theorems. For an exact unordered dictionary of \(n\) distinct keys from \(U\), with independently chosen values in \(V\), the number of states is \(\binom Un V^n\); lossless state identification therefore requires at least \(\lceil\log_2\binom Un+n\log_2V\rceil\) bits. Independently chosen deadlines from a set of size \(T\) add \(n\log_2T\) bits, unless encoded elsewhere or restricted/correlated by the API. Choosing a representation can move this information into ordering, addresses, compressed blocks, or an external log. It cannot remove independent information while retaining equivalent semantics.

## 4. Translation obligations for a finite exact state engine

| The paper measures or assumes | What must be established before claiming a state-engine gain |
|---|---|
| Cell probes or word-RAM steps | Actual hash/decoder work, cache lines, serial dependencies, instruction widths, temporary allocations |
| Relative bytes moved | Algorithm to find a valid relocation, its CPU time, references/handles, bytes written to persistent storage |
| Entropy or information minimum | Actual key/value/deadline distribution; hash seeds, pointers, index tables, allocator slack, log and snapshot memory |
| Expected/amortized time | Tail latency and exceptional rebuilding/failure protocol; expected bound alone is insufficient |
| High probability for oblivious polynomial sequence | Adaptive keys, malicious collision queries, retries, unbounded service lifetime and failure accounting |
| Insertion-only/fixed universe/fixed capacity | Arbitrary overwrite, delete, expiration, resize, migration and tombstone semantics |
| Retrieval/distributor | Independent exact membership or liveness validation before accepting a result |
| Relocatable records | Lifetime protocol for borrowed values; pins, stable indirection, or a changed interface with costs counted |
| Linearizable single-key set | Values, reclamation, snapshots, multi-key isolation and crash durability |
| Stochastic concurrent memory | A matching scheduling/coherence model and measured contention, not presumed free concurrency |

No artifact here establishes a Rust 1.100.0 implementation or isolated-hardware measurement. Those are tasks for the root research process. Operation counts are acceptable for falsifying a cost hypothesis but cannot be reported as isolated nanosecond performance.

## 5. Novelty exclusions and further primary-source leads

The following are established prior art: contextual tiny pointers; reversible quotienting; metadata in permutations; entropy-block decoding; history-independent topology compression; subtree fullness certificates for incremental hashing; correlated cuckoo choices; sunflower-derived equal-sum bundling; fragmentation to escape contiguity restrictions. A new name or application does not establish a new algorithm.

Pending deeper audits, not used as proved results here:

- Chen, Mao, Zhang, **Long Arithmetic Progressions in Sparse Subset Sums: A Computational Perspective**, [SODA 2026 DOI 10.1137/1.9781611978971.132](https://doi.org/10.1137/1.9781611978971.132). Jin §6 invokes its constructive theorem; the original full proof remains to be audited before importing it.
- **Greedy Open Addressing Revisited: Beyond Yao's Lower Bound**, [STOC 2026 DOI 10.1145/3798129.3800823](https://doi.org/10.1145/3798129.3800823).
- **Fingerprint Filters Are Optimal**, [arXiv:2510.18129](https://arxiv.org/abs/2510.18129), FOCS 2025; approximate membership does not directly satisfy exact dictionary semantics.
- **Beyond the Static Barrier for Ordinary Dynamic Approximate Membership**, [arXiv:2608.22413](https://arxiv.org/abs/2608.22413).
- Grigorescu et al., **Full Local Decodability with Few Queries: Equivalence and Separations for Linear Codes**, [author publication page](https://cs.uwaterloo.ca/~elena-g/publications-codes.html), STOC 2026. Decoding under a corruption promise is not automatically constant-time exact state membership.

Searches included latest hashing, succinct dictionaries, allocator movement/fragmentation, entropy encoding, dynamic retrieval, cell-probe lower bounds, local decoding, and primary venue/author pages. This is a selective audit of high-potential bridges, **not** proof of exhaustive coverage of every 2026 paper.

## 6. Supplementary novelty gate: exact page deadline certificates from two moments

Root asked whether maintaining count and two centered moments can certify that a page has no expired deadlines after renewal, using a conservative fallback scan. This section audits prior art and proves only the elementary certificate and an obstruction. It does not inspect or endorse any root implementation.

### 6.1 Closest prior art located

1. **Samuelson, How Deviant Can You Be? (JASA 1968).** [DOI](https://doi.org/10.1080/01621459.1968.10480944), [original article scan](https://gwern.net/doc/statistics/probability/1968-samuelson.pdf). Read the four-page original. For \(n\) real observations, population standard deviation \(\sigma\), each lies in \(\mu\pm\sqrt{n-1}\sigma\). Equality is possible with one exceptional observation and all others equal. This finite-population bound is classical; earlier Laguerre history is discussed in [Jensen–Styan's historical study](https://web.tecnico.ulisboa.pt/~mcasquilho/compute/qc/,standarddev/2001JensenStyan.pdf). No novelty attaches to the bound or its use as a conservative extremum estimate.

2. **Zhang, Ramakrishnan, Livny, BIRCH (SIGMOD 1996).** [Official paper landing page](https://sigmodrecord.org/1996/06/24/birch-an-efficient-data-clustering-method-for-very-large-databases/), [DOI](https://doi.org/10.1145/233269.233324), [original proceedings PDF](https://sigmodrecord.org/publications/sigmodRecord/9606/pdfs/235968.233324.pdf). Read §4, Definition 4.1 and Theorem 4.1. The clustering feature \((N,LS,SS)\) is exactly a count, linear sum, and squared sum with additive merging. Thus the maintained summary algebra is old. Clustering is a different application and does not by itself prove a deadline-pruning algorithm exists.

3. **Gan et al., Moment-Based Quantile Sketches for Efficient High Cardinality Aggregation Queries (PVLDB 2018).** [Original author PDF](https://edgan8.github.io/assets/papers/moments-paper.pdf); read §5 and Algorithm 2. A threshold-query cascade first uses min/max, then Markov moment bounds, then tighter moment bounds, before maximum-entropy quantile estimation. Bounds apply to every distribution matching the moments. This is direct prior art for moment summaries used as cheap conservative threshold filters. Its final fallback is an approximate quantile estimate, not an exact deadline scan, and its sketch maintains extrema separately. It cites Racz, Tari, Telek, **A moments based distribution bounding method** (2006); that original was not independently read in this pass.

4. **Xia et al., Indexing Continuously Changing Data with Mean-Variance Tree (2008; conference predecessor 2005).** [Original author PDF](https://www.cs.purdue.edu/homes/sunil/pub/IJHPCN.pdf), [DOI](https://doi.org/10.1504/IJHPCN.2008.022302), [institutional bibliographic record](https://repository.lsu.edu/eecs_pubs/2685/). Read §§3.1–3.4 and update/query evaluation. MVTree indexes per-item historical mean/deviation intervals to reduce maintenance. Current exact values remain in leaves; when a value leaves its interval, the interval is repaired. It is an exact index with a tolerance/update tradeoff, not a probabilistic omission of outliers. Its variance parameter is not the exact simultaneous page variance proposed here.

**Novelty decision:** no exact TTL-page Samuelson implementation was located by the searches below. That absence is weak evidence and does not establish originality. Count/two-moment maintenance, finite-set extremum bounds, threshold-filter cascades, and tolerance-based index maintenance are all prior art. Classify the proposed finite experiment as a classical transfer control unless substantially stronger later novelty evidence appears.

Search terms included `Samuelson database`, `Samuelson filter database`, `Samuelson deadline`, `mean variance zone map`, `sum of squares query pruning`, `expiration moments cache variance`, `moment based threshold query`, and the exact titles above. Search results that merely combined unrelated items on an aggregator page were not treated as evidence.

### 6.2 Certificate, correctness, and arithmetic requirements

Let the **currently live finite** deadlines be \(d_1,\ldots,d_n\). At a fixed page origin \(b\), maintain
\[
S_1=\sum_i(d_i-b),\qquad S_2=\sum_i(d_i-b)^2,\qquad D=nS_2-S_1^2\ge0.
\]
For horizon \(h\), put \(q=S_1-n(h-b)\). A sufficient certificate for every deadline to exceed \(h\) is
\[
n=0\quad\text{or}\quad \big(q>0\ \wedge\ q^2>(n-1)D\big). \tag{C}
\]
All quantities are exact integers when deadlines are integers. Square roots and division are unnecessary. Nonexpiring entries can be excluded from this finite-deadline summary, provided their count/liveness semantics are represented correctly.

**Proof, provided here for auditability.** Set \(a_i=d_i-\mu\), where \(\mu=b+S_1/n\), and \(V=\sum_i a_i^2=D/n\). For a fixed \(j\), \(a_j=-\sum_{i\ne j}a_i\). Cauchy–Schwarz gives \(a_j^2\le(n-1)(V-a_j^2)\), hence \(|a_j|\le\sqrt{(n-1)D}/n\). Thus \(d_j\ge b+(S_1-\sqrt{(n-1)D})/n\). Condition (C) places this lower bound strictly above \(h\). For \(n=1\), \(D=0\) and (C) is exactly \(d_1>h\). Failure of (C) says **unknown**, never “expired.”

This proof is a standard Cauchy/Samuelson derivation, not new mathematics. With fixed \(b\), replacing deadline \(d\) by \(d'\) subtracts the old first/second contributions and adds the new ones. A changed origin \(b'=b+c\) requires \(S'_1=S_1-nc\), \(S'_2=S_2-2cS_1+nc^2\). Exact updates and any scan must have a consistent snapshot or synchronization; racing scalar reads do not prove (C) for any actual state.

Capacity and timestamp bounds must justify the width of \(S_1,S_2,D,q^2,(n-1)D\), including intermediate products. Merely using `u128` does not cover unrestricted 64-bit deadlines times arbitrary page counts. A checked-arithmetic failure may conservatively choose a scan. Floating-point cancellation in \(nS_2-S_1^2\) can be unsound if it understates variance. Exact bounded arithmetic is the clean finite experimental model.

### 6.3 Equal-moment obstruction and where the certificate loses selectivity

The classical Prouhet construction gives
\[
A=\{0,3,5,6\},\quad B=\{1,2,4,7\};\qquad |A|=|B|=4,\quad\sum A=\sum B=14,\quad\sum A^2=\sum B^2=70.
\]
At horizon \(0\), A contains an expired deadline and B does not. Any common integer translation preserves the collision and moves the example to positive timestamps. Therefore no decision rule using only count and the first two moments can always decide whether a page is expired-free. A conservative rule must sometimes scan even a page with no expiration.

For arbitrary fixed moment order \(r\), partition \(0,\ldots,2^{r+1}-1\) by parity of binary digit sum. The signed generating polynomial
\[
\prod_{j=0}^{r}(1-z^{2^j})
\]
has a zero of order \(r+1\) at \(z=1\). Applying \((z\,d/dz)^k\) for \(0\le k\le r\) proves equality of the first \(r\) power sums, including cardinality, while the two minima differ. This is the Prouhet–Thue–Morse construction, not a new impossibility technique. Primary background: [Bolker, Offner, Richman, Zara, arXiv:1304.6756v1 / Journal of Combinatorics 2016](https://arxiv.org/html/1304.6756v1), DOI [10.4310/JOC.2016.v7.n1.a5](https://doi.org/10.4310/JOC.2016.v7.n1.a5); read the introductory equal-square example and the recursive regularity proof of Theorem 3.7. [Cloitre 2026, §1.1 and §4](https://arxiv.org/html/2604.06243v1) is a recent extension and recounts this classical construction; its additional new claims are not needed for the obstruction.

The certificate requires \(\mu-h>\sigma\sqrt{n-1}\). Thus growing page size or a broad/bimodal deadline distribution can degrade selectivity even when all deadlines exceed the horizon. A single extreme future deadline can increase variance enough to prevent certification. Whether avoided rescans repay the extra arithmetic/writes is a workload question. A useful finite control should report exact reads avoided, summary writes, checked-arithmetic fallbacks, and false-positive scans across renewal-heavy, clustered, broad, and adversarial equal-moment inputs. These are operation-count observations, not physical throughput claims.

## 7. Recoverable evidence and remaining actions

The intermediate directory `algorithm-paper-texts/` contains extracted original HTML texts for twelve recent papers and `manifest.json` with URLs and SHA-256 hashes of fetched HTML. These are reading aids; the canonical evidence is each original URL/version above. Do not silently substitute a later revision when a theorem's hypotheses change. Full article text should not be republished as an original research deliverable.

Next concrete actions for the root research process:

1. Preserve this audit and the retrieval manifest in the independent research checkpoint.
2. Treat A1's constructive-computation gap and section 6's prior-art/insufficiency boundaries as explicit gates before implementation claims.
3. If the moment control is run, label it transfer/falsification; compare full operation counts with an exact-min repair control under equivalent expiration semantics.
4. Complete the original Chen–Mao–Zhang constructive proof audit before claiming a fast sunflower-bundle implementation.
5. Verify any chosen representation against the exact operation/semantics vector in section 4, then test on isolated hardware when available. No merge or performance conclusion is warranted by this source audit alone.
