# Primary-source positioning and cost review

Issue #29. Reviewed 2026-11-29, Asia/Shanghai. Input checkpoint:
`e4743a0748e783bebbd7746edddb78c878ee7ef4`. Only that frozen audit and
public sources were consulted; no concurrent research branch was read.

This is a focused novelty and model audit, not a claim of exhaustive literature
coverage. The sources below establish substantial prior machinery. A new
specialized theorem may remain useful even when its implementation uses that
machinery. Absence of an exact matching paper in this search does not establish
worldwide priority.

## 1. Closest combinatorial controls

### Felsner: serial components and irrevocable online chains

Stefan Felsner, *On-Line Chain Partitions of Orders*, TCS 175 (1997),
283–292. [Original author PDF](https://page.math.tu-berlin.de/~felsner/Paper/on-line.pdf).
Inspected: definitions, Section 2 and Lemma 1, Section 3's up-growing result.

The source already decomposes width-two orders into serial incomparability
components. A nontrivial component has a unique bipartition up to exchanging
its sides; Lemma 1 gives rigidity when it is extended. The exact up-growing
bound `w(w+1)/2` concerns **irrevocable** assignments. Specializing the component
geometry to maximal arrivals is appropriate; claiming component rigidity as a
new discovery is not. That paper does not establish this task's durable
certificate contract.

### Explicit versus implicit coloring is an established distinction

M. J. Kashyop, N. S. Narayanaswamy, M. Nasre and S. M. Potluri,
*Trade-offs in dynamic coloring for bipartite and general graphs*,
[arXiv:1909.07854v3](https://arxiv.org/pdf/1909.07854v3), 2020.
Inspected: model, Section 3.1/Lemma 3, Section 3.3/Algorithms 4–6.

The paper separates explicit color maintenance from implicit color queries.
Its incremental graph model has a worst-case linear explicit recoloring
obstruction, and its implicit construction uses relative parity in union-find.
Its inputs are edge insertions on a fixed vertex set, not maximal arrivals in
a width-two poset. Thus its lower bound cannot simply be imported into the
restricted poset model. Conversely, implicit assignment is not itself a new
escape route. Count changed decoded assignments separately from rewritten
physical fields, especially when comparing its terminology with ours.

### Competitive recoloring is a different objective

Y. Azar, C. Machluf, B. Patt-Shamir and N. Touitou, *Competitive Vertex
Recoloring*, ICALP 2022, 13:1–13:20.
[Publisher and original paper](https://drops.dagstuhl.de/entities/document/10.4230/LIPIcs.ICALP.2022.13).
Inspected: definitions and Section 1's techniques/model discussion.

This work minimizes recoloring cost relative to an offline optimum, with
weighted vertices and online edges. Component flips and the ambiguity between
the two orientations of a connected bipartite component are explicit. The
objective is not a worst-case fixed budget per arriving poset element. Neither
its competitive guarantee nor a greedy small-component rule establishes such
a budget for #29.

### Adaptive chain covers already defer assignments

B. Bosek and P. Micek, *Variants of Online Chain Partition Problem of
Posets*, ENTCS 140 (2005), 3–13, DOI 10.1016/j.entcs.2005.06.028.
[Publisher](https://www.sciencedirect.com/science/article/pii/S1571066105051224),
[original article body on ResearchGate](https://www.researchgate.net/publication/220370201_Variants_of_Online_Chain_Partition_Problem_of_Posets).
Inspected: Section 4, printed pp.11–12, including the definition and explicit
statement `ACP_U(2)=2`, contrasted with ordinary `CPU(2)=3`.

The width-two existence result for two adaptive chains is therefore already
known. Assigning both colors to the current ordinal singleton tail and
permanently retaining one when it joins a rigid component fits that model.
The examined passage does not provide a stored exact historical-ideal API,
its metadata accounting, or a crash protocol. Those are separate obligations,
not grounds to claim the underlying two-color cover as new.

B. Bosek and P. Micek, *On-line Adaptive Chain Covering of Upgrowing
Posets*, DMTCS proc. AF (CLA '05), 2006, 37–48.
[Original publisher PDF](https://dmtcs.episciences.org/articles/3473/download).
Inspected: model pp.38–39, invariant/static-versus-dynamic discussion pp.40–42.

The algorithm initially assigns a nonempty set of colors to an event and may
later remove colors while retaining at least one; each color class must remain
a chain throughout. Its construction distinguishes fixed single-color points
from a dynamic multi-color region. This is an existing form of deferred
assignment. A changing concrete two-chain expression is a different model:
it can change an old event's decoded color, whereas the adaptive cover only
shrinks its allowed set. Neither model supplies durable old-certificate
interpretation without additional work.

## 2. Persistent representation is established machinery

### Immutable concatenation and its costs

H.-J. Boehm, R. Atkinson and M. Plass, *Ropes: an Alternative to Strings*,
Software—Practice & Experience 25(12), 1995, 1315–1330.
[Original paper, university copy](https://www.cs.tufts.edu/comp/150FP/archive/hans-boehm/ropes.pdf).
Inspected: printed pp.1316–1319, representation, concatenation and substring.

Shared immutable concatenation DAGs, constant-time creation of an unbalanced
concatenation root, substring nodes and the resulting access/rebalancing
tradeoff are explicit prior art. A bounded number of such nodes can encode a
large semantic change without moving payloads. That fact alone proves neither
bounded lookup cost nor history deletion. Any #29 contribution must come from
its poset-specific transition restrictions and certificate guarantees.

### Version persistence is not disk durability

J. R. Driscoll, N. Sarnak, D. D. Sleator and R. E. Tarjan,
*Making Data Structures Persistent*, JCSS 38(1), 1989, 86–124.
[Original author-hosted PDF](https://www.cs.cmu.edu/~sleator/papers/making-data-structures-persistent.pdf).
Inspected: introduction and linked-structure/access/update model, pp.86–89.

This paper distinguishes access work from physical update steps and allows old
versions to remain accessible. Its terminology concerns retained versions,
not crash recovery or synchronized storage. An immutable chain expression
must separately establish stable bytes, references, publication ordering and
retirement safety before it is a durable certificate.

## 3. Causal compression and lifecycle controls

### Tree clocks

U. Mathur, A. Pavlogiannis, H. C. Tunç and M. Viswanathan,
*A Tree Clock Data Structure for Causal Orderings in Concurrent Executions*,
ASPLOS 2022, 710–725.
[Original author PDF](https://cs.au.dk/~pavlogiannis/publications/papers/asplos22.pdf).
Inspected: Section 3, Algorithm 2, direct/indirect monotonicity and Section 4.

Join and monotone-copy operations use causal structure to avoid examining
unchanged clock entries. This is close prior art for the goal of charging work
to relevant changes rather than the entire participant vector. The examined
result is about computing specified causal orders of traces; it does not
establish arbitrary online chain recourse or our historical membership and
crash contract.

### Interval Tree Clocks

P. S. Almeida, C. Baquero and V. Fonte, *Interval Tree Clocks: A Logical
Clock for Dynamic Systems*, OPODIS 2008.
[Original author manuscript](https://gsd.di.uminho.pt/members/cbm/ps/itc2008.pdf).
Inspected: Sections 3–5, fork/event/join model, normal forms and operations.

Dynamic identity creation/retirement and normalized tree representations of
causal knowledge already have a concrete algebra here. Those capabilities
depend on the fork/event/join contract. They are not proof that arbitrary old
event records may be forgotten while retaining every requested historical
membership answer. #29 must specify what old handles still mean and what
retirement removes.

### Naiad and Timely frontiers

D. Murray et al., *Naiad: A Timely Dataflow System*, SOSP 2013.
[Original publication](https://www.microsoft.com/en-us/research/publication/naiad-a-timely-dataflow-system-2/),
[original PDF](https://www.microsoft.com/en-us/research/wp-content/uploads/2013/11/naiad_sosp2013.pdf).
Inspected: Sections 2.3, 3.3 and 3.4.

Naiad tracks minimal active pointstamps using occurrence/precursor information;
distributed progress requires an additional ordered-update protocol. This is
an established antichain-frontier use. A maximal boundary of a completed ideal
uses the dual direction, but dualizing a known boundary representation is not
an originality claim. An abstract boundary alone does not supply the complete
runtime evidence needed to advance it safely.

## 4. Parallel logging and anchor compression

### Taurus

Y. Xia, X. Yu, A. Pavlo and S. Devadas, *Taurus: Lightweight Parallel
Logging for In-Memory Database Management Systems*, PVLDB 14(2), 2021,
189–201. [Original author PDF](https://db.cs.cmu.edu/papers/2020/p189-xia.pdf).
Inspected: dependency-vector model, Sections 3 and 4.1, Algorithm 5.

Taurus records dependencies over parallel logs and compresses log vectors
relative to logged anchors. Decompression may increase coordinates to the
anchor; the paper explicitly charges the resulting recovery-parallelism
tradeoff. Thus this is a strong control for compression preserving sufficient
recovery ordering, but not exact reconstruction of every original dependency.
An exact query-relative quotient in #29 must state this semantic difference.

### SiloR

W. Zheng, S. Tu, E. Kohler and B. Liskov, *Fast Databases with Fast
Durability and Recovery Through Multicore Parallelism*, OSDI 2014.
[Original author PDF](https://wzheng.github.io/silor.pdf).
Inspected: Section 3 persistence-epoch protocol and Section 4 overview.

Multiple logs, an explicitly synchronized persistence epoch and checkpoint
truncation are established controls. The paper's durable release of results
to clients must not be silently equated with #29's stronger requirement that
the complete recoverable effect is stable before any permitted publication.
Its protocol is a control to compare against after observable contracts are
matched, not proof of those semantics for a new representation.

## 5. What this leaves as a defensible research contribution

The following are assessments of the #29 problem, not imported claims from
the papers:

1. A restriction-preserving adversary for bounded **semantic** recourse under
   up-growing width-two arrival answers a different quantified claim from the
   general edge-insertion lower bound. It must show that every prefix remains
   width two and that the last move defeats all orientations allowed by the
   budget, not merely one greedy algorithm.
2. A complete specialized transition theorem can prove that the only mutable
   combinatorial region is the last nontrivial incomparability component and
   a trailing singleton chain. The inherited component rigidity is credited;
   the specialized update representation and its exact cost are then proved.
3. If those transitions admit a bounded number of immutable expression nodes,
   the useful result is a separation between semantic recourse, physical
   metadata changes, and retained proof obligations. It is not a constant-time
   end-to-end algorithm unless discovery, access and reclamation are bounded.
4. Exact history reduction under an explicit retained-query contract could
   provide a useful interface between representation changes and recovery.
   Ordinary causality compression and approximate recovery anchors are the
   controls. General event deletion and exact arbitrary old queries are not
   automatically compatible.
5. The later exact frozen-cut interface and immutable clock refinement are
   reviewed in `FROZEN_CUTS_REVIEW.md` and `ADAPTIVE_CLOCKS.md`. The latter
   re-derives an adaptive-cover adapter with a generated-ideal proof and
   precise cost. It does not claim adaptive width-two covering or its known
   online-realizer connection as a new theorem.

No global novelty, engine speedup, concurrency protocol or memory-reclamation
algorithm is established by this literature pass.

## 6. Hostile acceptance cases for the two-root expression proposal

These remain controls for the earlier expression prototype. The later
frozen-cut and untagged-clock refinements avoid the expression history.

- Retain the **old expression roots and old cuts** together. Reusing old
  numeric cuts against a new chain layout can silently change membership.
- Count immutable arena nodes and all live historical roots. A constant-size
  certificate may retain a linear-size shared history. Repeated concatenation
  can create linear depth and linear traversal even with constant new nodes.
- Joining certificates from different layouts cannot assume componentwise
  maximum of their cut lengths. Charge conversion or prove a valid cross-root
  operation using stable event identity.
- A `Run(start,end)` may denote a contiguous arrival-ID chain only when that
  invariant is proved. A general chain side of a rigid component is not a
  contiguous numeric interval.
- Two legal chain prefixes need not form a dependency ideal. Verification
  must account for cross-chain predecessor edges.
- Under up-growing arrivals, old comparisons are immutable. Admitting late
  edges between old events invalidates that premise and may invalidate old
  certificates without an explicit repair protocol.
- A tuple of representation-root fields is not one atomic publication unless
  the machine/state model says so. Crash recovery must reject incomplete
  representation closures; durability of a root number alone is insufficient.

## 7. Search coverage and unresolved leads

Searches covered the exact phrases online chain partition with recourse,
up-growing recoloring, dynamic bipartite coloring, persistent chain names,
tree/interval-tree clocks, immutable concatenation, and dependency logging.
Primary original PDFs above were opened and the named sections inspected.
No copyrighted paper was copied into the repository.

The first attempt to obtain the 2005 Bosek–Micek paper was blocked: its
institutional download returned a wrapper and a guessed direct-content
endpoint was inaccessible. A later targeted search recovered the distinct
2006 DMTCS paper and then the original 2005 article body on ResearchGate.
The 2005 Section 4 definition and explicit width-two result were subsequently
read. This resolves the earlier access gap; it does not establish that the
2005 passage proves every operational cost claimed by the current prototype.

Felsner Section 4 also sketches a conversion from adaptive covers to online
realizers. Any new immutable two-coordinate clock variant must be compared
against that known connection; merely obtaining two causal coordinates from
an adaptive width-two cover is not sufficient evidence of originality.
This review does not rely on the unrestricted converse equivalence asserted
there, or assume that its model equals a durable certificate interface.

This was a bounded review of closest methods, not an exhaustive survey of
all 2026 mathematics and not a formal Lean verification.
