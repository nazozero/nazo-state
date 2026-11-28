# Prior-art audit: exact dictionaries and native record layouts

Audit date: 2026-11-28 UTC. Fixed nazo-state baseline:
`306d40af3cbf2fa591ddc7735064078ce2000903`.

This audit supports the frozen hypotheses in [DERIVATION.md](DERIVATION.md).
Public literature and upstream sources were read independently before those
hypotheses were disclosed to the auditor. The frozen hypotheses were read only
after the first-round freeze, for the mapping below. No other nazo-state research
branch, Issue body, candidate or experimental result was consulted. This document
reports no new performance measurements.

## Evidence and originality rules

- **Source-inspected:** the cited implementation and relevant functions were read
  at the stated commit. A version in `Cargo.toml` describes that snapshot; it does
  not independently establish which package release is newest.
- **Paper-inspected:** the relevant primary paper text was read. A theorem applies
  under its stated model, not automatically to a concurrent, expiring, durable
  state engine.
- **Documentation-only / abstract-only:** explicitly marked below; these are not
  substitutes for source or proof inspection.
- **Local deduction:** algebra or a counterexample derived from the frozen
  hypotheses. It is not attributed to an external author or presented as a new
  research result.

Independent rediscovery, an effective Rust implementation and empirical
improvement are different from algorithmic originality. No frozen hypothesis
currently establishes a new data structure. A later novelty claim must identify
the nearest mechanism, its exact difference, and evidence that the difference is
both new and consequential.

## Frozen-hypothesis mapping

| Hypothesis | Nearest established mechanisms | Current classification | What remains unproven |
| --- | --- | --- | --- |
| H1: address-residue pages | Quotienting and invertible bucket/key mappings [R1]; bucket packing and metadata/data layout [S1, S3]; stable compact dictionaries [R3]. | **Known mechanism.** Recovering omitted key bits from a bucket address is quotienting. Four exact residual identities and four native values in a 64-byte allocation is a particular layout experiment, not evidence of a new mapping algorithm. | Whether the actual alignment, overflow, growth and load-factor costs yield a useful advantage over equal-semantics controls. No original residual contribution has been identified. |
| H2: paired vacancy borrowing | Bucket sharing [R7], bucketized placement and relocation [R3, R10], plus quotienting [R1]. | **Known mechanism class.** Fixed disjoint page pairs pool eight slots; the ownership bit restores the home information lost by movement. The reduction below shows that this is not an independent two-choice allocation model. | Whether its home-first lookup policy and exact byte layout outperform a same-size eight-slot bucket and borrowing-disabled control. A distinct algorithmic contribution is unproven. Bagwell's partition-boundary redistribution is a relevant antecedent, not an assertion of identical code or policy. |
| H3: rank-addressed dense payloads | Bitmap-indexed packed arrays in AMT/HAMT [R7]; separate data/node bitmaps and packed payload indexing in CHAMP [R8]; variable-length compact arrays [R1]; dense values with compact indices [S3]. | **Known mechanism.** `popcount(bitmap before position)` as an array index is explicit prior art. Native generic payload ownership changes implementation obligations, not the originality of rank addressing. | Whether bounded movement, page allocation, actual vector capacity and drop behavior produce a useful dynamic layout. A new update algorithm or stronger bound has not been specified. |
| H4: metadata-free relocation | Exact quotient reconstruction requires sufficient bucket identity [R1]; context-assisted compressed addressing is also explicit in Tiny Pointers [R2]. | **Counterexample target, not a new mechanism.** Unrestricted relocation that erases home identity cannot implement an exact map. This is a consequence of non-injective representation. | A restricted placement invariant could make physical location informative again, but it would need a separate proof. The counterexample below does not rule out every metadata-free placement algorithm. |

### H2 reduction: a paired page is an eight-slot super-bucket

This is a local deduction from H2, not a literature attribution. Let
`B = 2^p`, `y = f(k)`, `home = y mod B`, `q = y >> p`, and
`partner = home XOR 1`. Define:

```text
super_bucket = home >> 1
home_parity = home & 1
super_residue = (q << 1) | home_parity
home_parity = (physical_page & 1) XOR ownership
```

Every key maps to exactly one of `B/2` disjoint super-buckets. Both physical pages
in a pair offer the same eight candidate slots, and `super_residue` retains the
key information not provided by `super_bucket`. The ownership bit encodes the
missing home parity; it does not remove that information cost. The representation
is therefore an eight-slot quotient bucket split across two physical lines, with
a home-first placement/search policy. This observation does not predict its
hardware performance, but it prevents an unsupported novelty claim based solely
on borrowing or on an independent two-choice theorem.

### H4 witness: indistinguishable map states

This is a local deduction under the relocation freedom in H4. Set `B = 2`, use
the identity bijection, and let both histories store the same value `v`:

```text
History A: insert key 0; store (residue 0, value v) in physical page 0.
History B: insert key 1; relocate (residue 0, value v) to physical page 0.
```

If occupancy, physical position, residue and value are the complete state, the
representations are identical. Yet `get(0)` must return `Some(v)` in A and `None`
in B. An exact decoder cannot produce both answers from the same state. Retaining
home choice, retaining the full key, or excluding one placement with a proved
invariant repairs this specific loss. A global load-factor condition does not.

## Source-level implementation snapshots

These snapshots were obtained through the GitHub connector. Permanent URLs make
the observations reproducible without following a moving default branch.

### S1. Abseil SwissTable

Commit: `476c5e0d491c80cd7d58dd62d6c7bb76b230e679`.
Evidence: **source-inspected**.

- [raw_hash_set.h](https://github.com/abseil/abseil-cpp/blob/476c5e0d491c80cd7d58dd62d6c7bb76b230e679/absl/container/internal/raw_hash_set.h)
- [Official design note](https://abseil.io/about/design/swisstables)

The implementation stores control bytes separately from record slots, filters by
seven hash bits, then checks full equality. Group probing precedes payload
access. The inspected source uses low bits for `H1` and the high seven bits for
`H2`. Small-object optimization already keeps suitably small tables inline.
Metadata-first access, vectorized fingerprints, delayed key comparison and
avoiding small-table allocations are established mechanisms.

### S2. hashbrown

Commit: `f5c588ae047169f30474a541668cc1a57cab2650`.
Snapshot package version: `0.17.2`. Evidence: **source-inspected**.

- [raw.rs](https://github.com/rust-lang/hashbrown/blob/f5c588ae047169f30474a541668cc1a57cab2650/src/raw.rs)
- [Cargo.toml](https://github.com/rust-lang/hashbrown/blob/f5c588ae047169f30474a541668cc1a57cab2650/Cargo.toml)

`ProbeSeq::move_next` increases its stride by `Group::WIDTH` and masks the next
position. The triangular sequence covers the groups of a power-of-two table.
The control tags and element storage remain separate. The package's default
hasher dependency is `foldhash`; comparing its default configuration with a
different hash function conflates hashing and layout. A component experiment
should include a common-hasher control without hiding the end-to-end cost.

### S3. Folly F14

Commit: `af9c96500b09d6d09a08bd9b44e157b968fa5c16`.
Canonical repository at inspection: `meta/folly` (the old `facebook/folly` URL
redirects). Evidence: **source-inspected**.

- [F14Table.h](https://github.com/meta/folly/blob/af9c96500b09d6d09a08bd9b44e157b968fa5c16/folly/container/detail/F14Table.h)
- [F14Policy.h](https://github.com/meta/folly/blob/af9c96500b09d6d09a08bd9b44e157b968fa5c16/folly/container/detail/F14Policy.h)
- [2019 original design account](https://engineering.fb.com/2019/04/25/developer-tools/f14/)

The inspected code uses nonzero **8-bit tags**, a header with 14 tag bytes and
hosted/outbound overflow counts, and usually 14 slots. Four-byte items use 12
slots to fit a cache line; 16-byte items receive extra alignment padding.
`F14Vector` uses `uint32_t` items to index a dense values array. These are direct
antecedents for compact metadata, overflow summaries and dense payload storage.
The 2019 article describes seven-bit tags: cite the pinned source when describing
the current implementation, rather than silently transferring the old detail.

### S4. Papaya

Commit: `92b44993fa149e68f57cb7b143cd0fb908b6e466`.
Snapshot package version: `0.2.5`. Evidence: **source-inspected**.

- [raw/mod.rs](https://github.com/ibraheemdev/papaya/blob/92b44993fa149e68f57cb7b143cd0fb908b6e466/src/raw/mod.rs)
- [raw/probe.rs](https://github.com/ibraheemdev/papaya/blob/92b44993fa149e68f57cb7b143cd0fb908b6e466/src/raw/probe.rs)
- [Cargo.toml](https://github.com/ibraheemdev/papaya/blob/92b44993fa149e68f57cb7b143cd0fb908b6e466/Cargo.toml)

`get` first performs an acquire load of entry metadata, then protects and loads
an entry pointer on a match, and finally checks key equality. Entries are boxed;
three low pointer bits encode copying/borrowed states during resize. The probe
limit is derived from capacity rather than loading a contended length on each
insertion. Metadata filtering, lazy record access, pointer tagging and guarded
borrowed values therefore have implementation precedents. Their synchronization
and reclamation obligations must remain in a concurrent comparison.

### S5. scc

Verified package documentation: **3.9.3**, dated **2026-11-23**.
Evidence: **source-inspected**, upgraded during the pre-measurement review.
Packaged source VCS SHA: `0225d01d5c809f28da3f7efa80b7bbee85e5fa5d`.

- [Versioned package documentation](https://docs.rs/crate/scc/3.9.3)
- [Archived GitHub repository](https://github.com/wvwwvwwv/scalable-concurrent-containers)
- [Current upstream named by its README](https://codeberg.org/wvwwvwwv/scalable-concurrent-containers)
- [Versioned crate archive](https://static.crates.io/crates/scc/scc-3.9.3.crate)

The package documents PAX layout, SIMD lookup, bucket read/write locks and
lock-free bucket-array resizing with incremental relocation. `HashIndex` uses
deferred reclamation; removed objects can remain until reader and epoch
conditions allow a later write or array destruction to reclaim them. Immediate
physical deletion is not equivalent to that contract. GitHub metadata confirmed
the old repository is archived and its README points to Codeberg. Direct web
retrieval remained unavailable, but the package cache subsequently supplied the
actual 3.9.3 source. The reviewer independently read `src/data_block.rs` and the
layout definitions in `src/hash_table/bucket.rs`. `DataBlock` stores separate
key and value arrays of `MaybeUninit<T>` behind `UnsafeCell`; the primary bucket
has 32 slots, occupancy/removed bitmaps, partial-hash metadata and a reader/writer
lock. Overflow uses linked eight-slot blocks. `MAP` and `INDEX` explicitly
select lock-protected and lock-free-read bucket access respectively. This is
source evidence for PAX-style field separation, bitmap vacancy metadata and
smaller linked overflow blocks, not merely terminology from the README.

The local source files were byte-compared with the cached crate archive; its
SHA-256 `e861fed1e7de8e481d9a1c05bb8f8a08eceb8d172dca86ddfbfb28f0376fe43f`
matches the research `Cargo.lock`. Source SHA-256 values are
`315e364e9413cf1fa549fb8efebb092b4272a5478b42dde45b66c66bc35d7718`
for `src/data_block.rs` and
`125f47d00b66be3e9706671ad3465672844d65c375cb3a0493ca83c3cc3f9c9f`
for `src/hash_table/bucket.rs`. The VCS identifier comes from the packaged
`.cargo_vcs_info.json`; no unverified GitHub mirror is used as the current source.

## Mathematical and algorithmic literature

### R1. Quotienting and compact variable-length dictionaries

Daniel K. Blandford and Guy E. Blelloch, *Compact Dictionaries for Variable-Length
Keys and Data, with Applications*. Evidence: **paper-inspected**, especially
sections 2.2, 3 and 4.

[Author-hosted full text](https://www.cs.cmu.edu/~guyb/papers/BB07.pdf)

The paper traces quotienting to Knuth, Cleary and subsequent compact dictionaries:
the bucket provides identity information, so only a quotient need be stored. An
invertible example is `g(s)=s>>q`, `h(s)=low_q(s) XOR h0(g(s))`, with reconstruction
`s=(g<<q) | (h XOR h0(g))`. It also treats variable-bit-length arrays, satellite
data and reconstruction for resizing. It gives the exact-set information bound
`log2 binomial(|U|,n)` and its sparse-set approximation. These mechanisms directly
cover H1's address-assisted identity compression; a different reversible mixer
alone does not change their algorithmic category.

### R2. Tiny Pointers

Michael A. Bender, Alex Conway, Martin Farach-Colton, William Kuszmaul and Guido
Tagliavini. arXiv:2111.12800v1 (2021-11-24); SODA 2023; TALG 2025.
Evidence: **preprint inspected; journal metadata/abstract inspected**.

[Preprint](https://arxiv.org/pdf/2111.12800)
| [Journal DOI](https://doi.org/10.1145/3700594)

The address depends jointly on a known owner/key `k` and a tiny pointer `p` via
`Dereference(k,p)`. For load `1-delta`, optimal pointer sizes are
`Theta(log log log n + log(1/delta))` bits for fixed-size pointers and
`Theta(log(1/delta))` expected bits for variable-size pointers. The owner is
essential context: this is not unconditional compression of arbitrary standalone
addresses. The paper also applies the mechanism to stable and variable-size
dictionaries. Context-dependent addressing and reduced pointer storage already
have a developed theoretical framework.

### R3. Iceberg Hashing and IcebergHT

Michael A. Bender et al., *Iceberg Hashing: Optimizing Many Hash-Table Criteria at
Once*, arXiv:2109.04548v3 (2023-10-22). Evidence: **paper-inspected**. The linked
IcebergHT repository was identified but its implementation was not audited here.

[Full text v3](https://arxiv.org/html/2109.04548v3)
| [IcebergHT implementation](https://github.com/splatlab/iceberghashtable)

Front-yard/backyard placement, stable records outside resizes, compact routing
and waterfall addressing are prior art. The latter changes assignments only for
records moving to newly added bins during partial expansion. The theoretical
space result includes `log2 binomial(|U|,n) + O(n log log n)` bits for the specified
key model. Cache guarantees have block-size assumptions: Theorem 2 requires bins
to fit the modeled block. Remark 2 explicitly says practical IcebergHT's `h=128`
does not satisfy the assumption for 64-byte CPU lines; behavior can instead
resemble two-miss cuckoo lookups. Large translation/page granularity is different.
Do not translate the theorem into a universal one-CPU-line claim.

### R4. Graveyard Hashing

Michael A. Bender, Bradley C. Kuszmaul and William Kuszmaul, *Linear Probing
Revisited: Tombstones Mark the Death of Primary Clustering*,
arXiv:2107.01250v1 (2021-07-02). Evidence: **primary abstract inspected**.

[Paper and abstract](https://arxiv.org/abs/2107.01250v1)

At load `1-1/x`, deliberately managed tombstones can yield expected `O(x)`
operation cost instead of classical insertion clustering. The external-memory
corollary is `1+o(1)` expected block transfers when `x=o(B)`. This does not say
arbitrary accumulated tombstones are beneficial. It establishes that deletion
and rebuild policy, not merely the presence of a tombstone, determines the
relevant asymptotic behavior.

### R5. Elastic and Funnel Hashing

Martin Farach-Colton, Andrew Krapivin and William Kuszmaul, *Optimal Bounds for
Open Addressing Without Reordering*, arXiv:2501.02305v2 (2025-02-28).
Evidence: **paper-inspected**.

[Full text v2](https://arxiv.org/html/2501.02305v2)

The stated model inserts `n-floor(delta*n)` keys into a fixed array without
moving previously inserted items. Elastic hashing attains `O(1)` amortized
expected probe complexity and `O(log(1/delta))` worst-case expected probe and
insertion cost; its non-greedy insertion is essential. Funnel hashing gives
`O(log^2(1/delta))` worst-case expected probes in the greedy setting. The paper
gives matching lower bounds for its models. The principal theorems do not supply
arbitrary-deletion, TTL, persistence or concurrent-update guarantees.

### R6. Decoupling greedy insertion and query

Martin Farach-Colton, Andrew Krapivin and William Kuszmaul, *Greedy Open Addressing
Revisited: Beyond Yao's Lower Bound*, STOC 2026. Evidence: **official conference
abstract only; full proof not obtained**.

[Official conference contents and abstract](https://acm-stoc.org/stoc2026/toc.html)
| [DOI](https://doi.org/10.1145/3798129.3800823)

The official abstract reports amortized expected `O(1)` query time and
`O(log(1/epsilon))` worst-case expected query time by decoupling greedy querying
from greedy insertion. A proposal based only on distinct insertion and lookup
probe policies must account for this recent precedent. Its stronger conditions
must be checked against the full paper before applying the result.

### R7. AMT/HAMT and adjacent-bucket sharing

Phil Bagwell, *Ideal Hash Trees*, 2001. Evidence: **paper-inspected**, sections 2
and 4.2.

[EPFL-hosted full text](https://lampwww.epfl.ch/papers/idealhashtrees.pdf)
| [EPFL publication record](https://infoscience.epfl.ch/entities/publication/b892b2ce-7bf0-41d2-b68c-fb44a3c64a33)

The AMT uses an occupancy bitmap and an ordered compact child array. Counting
set bits below a symbol yields the child's array index: H3's basic rank operation
is explicit here. The same paper's partition-hashing section checks adjacent
buckets for free space before splitting; it redistributes records and changes a
partition boundary. This is an antecedent for H2's capacity sharing, although H2
uses fixed pairs and ownership bits rather than that partition-table policy.
Neither the paper's disk-access experiments nor its asymptotic descriptions are
measurements of the current Rust prototypes.

### R8. CHAMP

Michael J. Steindorfer and Jurgen J. Vinju, *Optimizing Hash-Array Mapped Tries for
Fast and Lean Immutable JVM Collections*, OOPSLA 2015.
Evidence: **paper-inspected**, especially section 3 and Listing 2.

[Author-hosted full text](https://michael.steindorfer.name/publications/oopsla15.pdf)
| [Institutional record](https://ir.cwi.nl/pub/24029/)
| [DOI](https://doi.org/10.1145/2814270.2814312)

Separate data/node bitmaps describe compact node contents. Index computation is
the population count of bitmap bits preceding a selected position. The design
also treats deletion canonicalization and payload inlining. It directly precedes
H3's packed rank-addressed payload idea. Its evaluated implementation is an
immutable JVM collection; its performance does not establish the cost of moving
native mutable Rust values or of a different allocation strategy.

### R9. Time/space tradeoffs for succinct dynamic dictionaries

Michael A. Bender et al., *On the Optimal Time/Space Tradeoff for Hash Tables*,
arXiv:2111.00602v2 (2021-11-04), STOC 2022.
Evidence: **primary abstract inspected**.

[Versioned preprint](https://arxiv.org/abs/2111.00602v2)
| [Publication DOI](https://doi.org/10.1145/3519935.3519969)

For the stated `Theta(log n)`-bit key/value setting, the result gives `O(1)`
queries, `O(k)` updates and `O(log^(k) n)` wasted bits per key with high
probability. The matching lower bound covers a specified broad class, not every
conceivable machine model. An `O(log log n)` redundancy bound for stable hashing
must not be misreported as an unconditional barrier for all dynamic dictionaries.

### R10. Classical relocation and probe balancing

These are baseline mechanism references, not claims that any complete frozen
prototype is identical to them.

- Pagh and Rodler, [*Cuckoo Hashing*](https://doi.org/10.1016/j.jalgor.2003.12.002),
  Journal of Algorithms 2004. **Primary abstract inspected:** bounded candidate
  lookup with relocation during insertion; the lookup guarantee does not make
  rehashing or insertion free.
- Pedro Celis, [*Robin Hood Hashing*](https://cs.uwaterloo.ca/research/tr/1986/CS-86-14.pdf),
  Waterloo thesis 1986. **Primary abstract inspected:** insertion policy reduces
  search-probe variance. Its reported bounds should not be transferred to every
  implementation called Robin Hood.
- Herlihy, Shavit and Tzafrir, [*Hopscotch Hashing*](https://cris.tau.ac.il/en/publications/hopscotch-hashing/),
  DISC 2008. **Author-institution bibliographic record and paper abstract
  inspected:** local neighborhoods and displacement are established, not a novel
  consequence of choosing a cache-sized neighborhood.

### R11. Static minimal perfect hashing

Ragnar Groot Koerkamp, *PtrHash: Minimal Perfect Hashing at RAM Throughput*,
SEA 2025. Evidence: **paper-inspected**. The artifact is identified, not source
audited in this report.

[Conference full text](https://drops.dagstuhl.de/storage/00lipics/lipics-vol338-sea2025/html/LIPIcs.SEA.2025.21/LIPIcs.SEA.2025.21.html)
| [DOI](https://doi.org/10.4230/LIPIcs.SEA.2025.21)
| [Artifact source](https://github.com/RagnarGrootKoerkamp/PtrHash)

PtrHash uses fixed-width pilots, cuckoo-like pilot selection, partitioning and a
cache-line Elias-Fano remap representation; it supports streamed prefetching.
Its approximately 2.4 bits/key describes the static mapping structure, not a
complete exact mutable dictionary with arbitrary values. The paper explicitly
reports inverse throughput in nanoseconds per key and discusses its memory
bandwidth assumption. Batched inverse throughput is not dependency-chain lookup
latency. Static membership verification and updates require additional machinery.

## Record layout, tree/trie and allocation precedents

| Ref | Primary source and evidence | Established mechanism and boundary |
| --- | --- | --- |
| L1 | Ailamaki et al., *Weaving Relations for Cache Performance*, VLDB 2001; [author-institution PDF](https://research.cs.wisc.edu/multifacet/papers/vldb01_pax.pdf). **Primary abstract/text inspected.** | PAX groups each attribute within a page. Separating key, deadline, discriminator and payload fields to avoid unused cache traffic is a known layout strategy; it does not alone establish a new storage unit. |
| L2 | Rao and Ross, *Making B+-Trees Cache Conscious in Main Memory*, SIGMOD 2000; [official proceedings abstract](https://sigmod.org/publications/discs/2001/out/p_makingbtreescacjuke.htm). **Abstract-only.** | CSB+-trees place siblings contiguously and retain the first child's address. Replacing multiple pointers with a base plus arithmetic is established. |
| L3 | Leis, Kemper and Neumann, *The Adaptive Radix Tree*, ICDE 2013; [author PDF](https://www.db.in.tum.de/~leis/papers/ART.pdf). **Paper-inspected.** | Adaptive node fanout, path compression, lazy expansion and order-preserving native-key transformations. Range/prefix semantics differ from an unordered exact map. |
| L4 | Mao, Kohler and Morris, *Cache Craftiness for Fast Multicore Key-Value Storage*, EuroSys 2012; [author PDF](https://pdos.csail.mit.edu/papers/masstree%3Aeurosys12.pdf). **Primary abstract/introduction inspected.** | Masstree combines fixed key slices, tree fanout, prefetching and read paths without shared writes. Concurrency control and reclamation remain part of its contract. |
| L5 | Ferragina and Vinciguerra, *The PGM-index*, PVLDB 2020; [publication PDF](https://www.vldb.org/pvldb/vol13/p1162-ferragina.pdf), [author project](https://pgm.di.unipi.it/). **Primary abstract/project documentation inspected.** | Model-based location with bounded correction and compressed learned indexing already exist. A new arithmetic predictor must account for input distribution, error correction and update costs. |
| L6 | Leijen, Zorn and de Moura, *Mimalloc: Free List Sharding in Action*, MSR-TR-2019-18; [report](https://www.microsoft.com/en-us/research/wp-content/uploads/2019/06/mimalloc-tr-v1.pdf). **Paper-inspected.** | Page-local allocation/free lists, separate remote-free handling and periodic slow-path maintenance. Arena/slab locality and batched remote reclamation are not independently novel. The 2019 report is a design source, not a claim about current allocator rankings. |
| L7 | Aigner et al., *Fast, Multicore-Scalable, Low-Fragmentation Memory Allocation through Large Virtual Memory and Global Data Structures*, OOPSLA 2015; [author project](https://scalloc.cs.uni-salzburg.at/), [preprint](https://arxiv.org/abs/1503.09006). **Primary abstract/project inspected.** | scalloc uses virtual spans and global reuse structures. Virtual address reservation, physical commitment, object reuse and locality must be accounted for separately. |
| L8 | Powers, Tench, Berger and McGregor, *Mesh*, PLDI 2019; [author PDF](https://people.cs.umass.edu/~mcgregor/papers/19-pldi.pdf). **Paper-inspected.** | Physical-page consolidation without changing object virtual addresses is possible using suitable non-overlapping layouts and remapping. This depends on OS virtual-memory mechanisms; it is not cost-free movable native storage. |

## Novelty-trap and comparison matrix

| Proposed claim | Existing mechanism or missing condition | Required evidence before retaining the claim |
| --- | --- | --- |
| The page address replaces part of the key. | Quotienting [R1]. | Identify a new invariant, bound or operation beyond a reversible split and byte packing. |
| A neighboring page donates its unused capacity. | Bucket sharing [R7]; H2's disjoint-pair reduction. | Compare the same information content and pooled capacity, including partner traffic and worst-case concentration. |
| Popcount eliminates per-slot pointers. | AMT/HAMT and CHAMP [R7, R8]. | Specify a distinct update/placement mechanism; charge shifts, descriptors, capacity and allocation. |
| Small tags give exact equality for arbitrary keys. | Swiss/F14 tags are filters [S1, S3]; quotienting is exact only with recoverable identity. | Prove injectivity or retain a complete equality check. Hash collision probability is not exact map semantics. |
| A tiny pointer defeats the address-space information bound. | Tiny Pointers use owner/key context [R2]. | Include all contextual information and the dereference-table cost. |
| A new eight-/sixteen-lane SIMD layout is a new hash algorithm. | Group filtering and cache-sized bucket layout [S1-S3]. | Separate a useful implementation improvement from a new data structure. |
| No full rebuild means zero resize cost. | Incremental relocation and waterfall addressing [R3, S4, S5]. | Measure moved bytes, lookup forwarding, temporary memory, pause distributions and eventual completion. |
| Stable records imply free zero-copy reads. | Stability, borrow lifetime and concurrent reclamation are distinct [R2, R3, S4, S5]. | State exactly when values may move, who excludes mutation and when storage may be reused. |
| Near-one block access means one CPU cache miss. | The block model and alignment assumptions matter [R3]. | Match record and block sizes to actual hardware; do not infer unavailable PMU counters. |
| An MPHF's bits/key is the whole engine's storage cost. | Static mapping metadata excludes keys, values and dynamic engine state [R11]. | Account for exact membership, payloads, TTL, updates, synchronization and durability. |
| A one-thread native integer map beats a network state engine. | Different key, transport, concurrency and persistence semantics. | Report dictionary and engine tiers separately; preserve the fixed baseline's contract in an engine claim. |
| Fewer allocated bytes necessarily mean lower latency. | Packing may add decoding, dependent loads, shifts and maintenance. | Repeated measurements at equal semantic and occupancy settings, with allocation and growth included. |

## Interpretation for this research stage

H1, H2 and H3 remain worthwhile falsifiable layout experiments, but their core
mechanisms are already known. H4 supplies a narrowly scoped correctness
counterexample unless a stronger invariant is introduced. A positive benchmark
can justify retaining an implementation or motivate a new question; it cannot
by itself establish originality or a full-engine speedup.

The next audit action is to inspect the implemented invariants and experiments
against these mappings. An originality claim remains unproven until a concrete
additional mechanism survives the nearest-prior-art comparison, counterexamples
and independent review.
