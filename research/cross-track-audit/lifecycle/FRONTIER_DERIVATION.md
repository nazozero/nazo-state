# Dependency ideals, information, and prefix-stream representations

Status: complete elementary proofs below and independent finite verification. This is a cross-track deduction from known order theory, not a new theorem claim.

## 1. Model and the exact reachability assumption

Let `P=(E,<=)` be a finite poset of one-shot milestones. If `x<=y`, milestone `x` must complete before milestone `y`. Assume the only scheduling constraints are this precedence relation and that every downward-closed subset is observable as a completed frontier. This last condition holds in the abstract asynchronous model: any ideal has a linear extension followed by a linear extension of its complement. It need not hold in an implementation that adds a total-order queue, a lock, or an atomic batch.

An exact representation answers membership of every event in the completed set. If a query only asks one coarse predicate, or if only a restricted subset of ideals is reachable, replace the set of all ideals by the distinct reachable answer classes. Hidden physical layout, logs, retained history and decoder state count as representation information.

## 2. Information bound

Let `A` be an antichain of maximum size `w`. For each subset `B` of `A`, define the ideal `I_B = downward_closure(B)`. Because distinct members of `A` are incomparable, `I_B intersect A = B`. Therefore `B -> I_B` is injective. There are at least `2^w` ideals, and any representation that exactly distinguishes all ideals needs at least `ceil(log2 |J(P)|) >= w` bits over its total observable state.

This is not a lower bound of `w` words, cache misses, CAS operations, or extra index bits. The bits may already be in the records or layout. A machine scalar can encode many independent bits; the rejected representation is a single *ordered prefix frontier*, not every scalar encoding.

## 3. Exact fixed prefix-stream partition bound

Suppose events are partitioned permanently into streams; each stream has one fixed total order and its completed events must always be exactly a prefix. All ideals of `P` must remain expressible, and the representation may not add new precedence constraints between originally independent events.

If a stream contains incomparable events `x,y`, assume its order puts `x` before `y`. The ideal `downward_closure(y)` contains `y` but not `x`, so it cannot be a prefix of that stream. Thus every stream must be a chain of `P`. Conversely, for any chain partition every ideal intersects each chain in a prefix, so recording one cut per chain represents every ideal (cross-stream dependency consistency must still be checked).

The minimum number of such streams therefore equals the minimum chain partition size, which is `w` by Dilworth. This is a *restricted representation theorem*, not a claim that `w` integer fields are information-theoretically necessary for all encodings.

## 4. Avoiding a false dimension claim

Poset width, order dimension and representation bit complexity differ. An antichain of `n>=2` elements has width `n`, but is embedded by the two-dimensional points `(i,n-i)`, hence has order dimension two. It still has `2^n` ideals and needs `n` total bits to represent every subset exactly. No result here identifies width with vector-clock dimension.

Dilworth's original paper, Theorem 1.1, is the prior art for the chain partition equality. Its Theorem 1.2 concerns finite distributive lattices and products of chains. The present proof states the actual prefix-stream assumption instead of silently borrowing a theorem about a different embedding.

Primary source: R. P. Dilworth, *A Decomposition Theorem for Partially Ordered Sets*, Annals of Mathematics 51(1), 1950, pp. 161–166, https://mathweb.ucsd.edu/~asuk/dilworth.pdf . Independently retrieved by the mathematical-source audit.

## 5. Transfer to the frozen research

- #5's incompatible commit and expiry cuts are the two-event obstruction to one common exact prefix order. Tuple encoding and conservative filtering remain valid escape routes.
- #7's recoverable dependency closure is a downward-closure obligation *after the correct recovery-dependency relation and stable-before-publication rule are specified*. A durable position vector that ignores required edges is not an ideal certificate.
- #17's static serializability graph has to be acyclic before it can serve as a poset. Its static SSN/ESSN certificate does not establish that a concurrently assembled graph is complete.
- #2's borrower-release-before-owned-extraction and #5's recovery-retention-before-discard are distinct milestone edges. A single TTL deadline does not establish either edge.
- Chain-based compression is most plausible when the dependency structure has few chains or repeated predecessor closures. The cost of discovering, maintaining, splitting and retiring this structure must be charged. A total commit queue reduces the reachable frontier family by adding order, which trades away concurrency rather than disproving the bound.

## 6. Offline representation is not an online construction

An offline width-`w` chain cover does not automatically provide an irrevocable online assignment into `w` append streams. Even upward-growing arrival of new maximal events can require a third stream at width two: present `a` and `b` incomparable, then `c` above both. If `c` is assigned to `a`'s stream, present `d` above `a` but incomparable with `b,c`; neither existing stream can append `d`. If `c` used `b`'s stream, interchange `a,b`. The final poset still has width two, and offline reassignment solves it. A durable log cannot silently rewrite already published stream assignments for free.

The mathematical-source audit records the original online-chain literature and its exact arrival/reassignment models. The implication here is narrowly that chain discovery, stream reassignment and old-certificate repair are part of the construction cost.

## 7. Finite verification

`check_connections.py` enumerates every forward-edge DAG through six events, deduplicates transitive closures, and verifies the ideal count/injection and chain-cover equality by separate subset enumeration and partition dynamic programming. It checks **5,231 distinct naturally labelled posets and 101,658 ideals**. Every finite poset admits a natural labelling under some linear extension; this finite check therefore covers the isomorphism types through six events, but the proof for arbitrary size remains the argument above plus Dilworth's theorem.

## 8. Research value and limit

This makes the semantic distinction between true correlations and artificial restrictions explicit. If workload semantics genuinely share a lease (#5), the family of reachable answers shrinks. If an optimizer merely refuses otherwise legal independent schedules or changes returned ownership, it has changed the contract. A useful new research question is whether reachable dependency ideals admit a dynamically maintained compressed certificate cheaper than a full per-stream vector, with all edge discovery, publication, logging and recovery work counted. Existing Taurus/SiloR/Timely methods remain controls; no novelty is established here.
