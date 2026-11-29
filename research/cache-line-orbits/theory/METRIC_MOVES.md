# Metric transport, physical line activation, and the finder boundary

Issue #34; parent evidence is fixed at
[`16a49082ccec43d00c354bae1e640487ecfb5a52`](https://github.com/nazozero/nazo-state/tree/16a49082ccec43d00c354bae1e640487ecfb5a52/research/issue28-marked-layout).
In particular, `theory/identity.md`, `theory/discovery.md`, and
`theory/TYPED_INDEX.md` were read. This note extends that restricted mathematical
model. It does not turn a mathematical metric into a measured CPU latency.
The elementary transport and shortcut arguments are not claimed as new
worldwide mathematics. Their specific identity-preserving, line-cost interface
and countercontrols are the research result being developed here.

## 1. A cost that distinguishes representation from payload

For an exact relocation plan P, let M(P) count moved surviving records. Let
S(P), D(P) be the sets of **physical cache lines** containing source and
destination fields actually read and written by that plan. Mandatory request
fields may be included in both sets. Use the declared objective

    C(P) = a M(P) + b B(P) + sum_(u moved) d(src(u),dst(u))
           + A(S(P),D(P)),

where a,b >= 0, B is the bytes actually transferred, d is a nonnegative
directed metric (triangle inequality; symmetry is unnecessary), and A is
nondecreasing separately under source- and destination-set inclusion. Thus
nonnegative cold-line, write-ownership, page, or NUMA-domain activation charges
can be represented as set costs. These are frozen mathematical charges, not
claims that hardware charges them independently or additively.

The metric locations in the theorems are **block/region labels**: all slots
inside the same region have zero distance in this transport model. The
actual slot addresses still determine S,D. A metric on individual byte
addresses would need to charge the internal distance from an incoming slot
to a different outgoing slot; that stronger model is not silently used.
For the theorems below, moving a fixed-size handle has the same transport weight
regardless of its payload. A 4 KiB heap payload is **not** counted as 4 KiB
moved merely because its owning pointer changes slot. Conversely, moving an
inline 4 KiB payload cannot be charged as an 8-byte pointer move.

Do not include a globally maintained finder index in S,D unless all of its
reads/writes are actually included. The following proofs reduce the endpoint
relocation plan. They do not reduce finder work, index maintenance, reference
reclamation, concurrent validation, or allocator work by implication.

## 2. Fixed-endpoint shortcut theorem

Keep the parent's class-homogeneous placement rule. No surviving record
changes class. First consider no fresh insertion; specified deletions have
already selected the exact survivor set. Let E[i,t] be the old survivor
counts and y[i,t] a feasible prescribed endpoint with the same totals.
For the physical-field subset claim, use fixed class-specific cells within
each block, with one or more cells per class and no required compact-array
order. This prevents a canceled class-A move from displacing a class-B
incoming field. A one-line block can instead charge its whole line, but a
multi-line compacting implementation needs a separately proved slot lift.
Transport cost is the same metric for all identities of one class. Equal
handle size also makes the byte charge uniform within a class.

**Theorem 1.** For every exact realization P of y, there is a realization P'
that moves precisely

    sum_(i,t) max(E[i,t] - y[i,t], 0)

surviving identities and satisfies C(P') <= C(P). Its source and destination
line sets can each be chosen as subsets of those of P. It has no transfers
out of class-count-neutral cells.

**Proof.** Work separately for each class. Make one directed edge i->j for
each exact identity whose endpoint differs from its source. At each vertex,
outdegree minus indegree is E[i,t]-y[i,t]. Delete directed cycles by keeping
all cycle identities at their original cells. Decompose the remaining
integral flow into paths from surplus cells to deficit cells. Replace each
path by one edge from its initial source to its final destination: move the
path's first exact identity directly to the final block, and retain all other
path identities at their original cells. Same-class placement homogeneity
makes that exact reassignment legal. Repeated path endpoints are matched to
distinct physical source and destination slots. Every identity survives
exactly once; full keys and native payloads are unchanged.

The triangle inequality bounds the direct edge by the sum of the path's
edge costs. Every new source is an old path source. Destination slots can be
selected from the original incoming-destination slots: canceling k incoming
and outgoing edges returns k original occupants, which can obstruct at most
k of those slots, while the required incoming population falls by k.
Moving a remaining destination between same-block slots has zero region
metric distance. The chosen destination fields and their physical line sets
are subsets of the original ones. Each path
now moves one identity instead of its positive number of edges, so movement
and equal-size byte charges do not increase. The number of paths is exactly
the total surplus. No realization can move fewer identities, because each
surplus cell must export its excess. QED.

This is an endpoint theorem, not a promise that an arbitrary in-place
execution order has no temporary storage. Inter-class swaps may require a
temporary handle. It also does not cover key-specific allowed destinations.
Deleting a *named* record still requires the parent's exact identity anchor.

Fresh records can be admitted with an uncharged external source: any path
starting with a fresh token can instead place that same fresh token at the
path's final destination and keep the displaced old identities in place.
This extension requires that the new token is not pinned to its first
physical block and that its initial placement has no omitted location cost.

## 3. Bounded metric-optimal support for the typed-cell grow request

Specialize to the parent's typed-cell model: q classes, at most one record
of each class in each block, and total capacity c_i. Every old block is
saturated, |M_i|=c_i. Increase one anchor's capacity by one and insert one
fresh class-a record, without pinning that record to the anchor. All records
are represented by equal-size handles; **all classes share the same metric
transport charge**. Costs A may include the anchor's mandatory metadata line.

**Theorem 2.** If this request is feasible, there is a globally minimum-cost
exact plan that changes at most q data blocks and moves at most q-1 old
handles. It is an alternating path with no repeated carried class.

**Proof.** Start from a globally minimum-cost exact endpoint. Apply Theorem 1
within each class, including its fresh-record extension. Consequently each
old handle transfer runs from a block originally containing its class to a
block originally missing that class. The new record is also placed in a
block originally missing its class.

The remaining directed transfer graph on blocks has one external insertion
edge. All old blocks were full, and only the anchor has one additional
capacity; every final block is full as well. Conservation therefore gives a
directed path from the fresh record's receiving block to the anchor.
Retain one simple such path and discard the other transfers. Its internal
block receives a class it originally lacked and exports a class it
originally contained; the anchor receives the final class in its newly
available capacity. Applying exactly this path is valid and preserves every
discarded-path identity in place. Its edge cost and activated line sets are
subsets of the original plan's.

If the carried class repeats along the path, shortcut from the earlier
handle source to the later destination for that same class. The deleted
intermediate blocks retain their original records. If the repeated class
is the fresh class, place the fresh record at the later destination and
delete the prefix. Otherwise the common metric's triangle inequality makes
the direct transfer no more expensive than the deleted path. This step
requires the **same transport weight across classes**, not only within a
class: the deleted path can contain other classes. Endpoints are old
physical fields, so their source/destination line sets only shrink. Repeat
until carried classes are distinct. There are at most q such classes, at
most q receiving blocks, and at most q-1 old-handle transfers. The result
costs no more than a global optimum and hence is optimal. QED.

The proof gives a finite constructive search: enumerate simple class/block
paths of at most q receiving blocks, check original masks, and evaluate the
actual line-set objective. A crude bound is O(q^q N^q) candidate work before
cost evaluation. The result therefore removes a **support** obstruction; it
does not prove cheap optimal discovery. The parent's unweighted q-vertex
BFS and arbitrary mask-bucket witness are not weighted-optimal algorithms.

For line activation, a block may span several real lines. Then S,D must be
the union of the real fields used by the path. The subset proof still works
when a shortcut retains the same earlier source and later same-class
destination fields. Assuming that every abstract block costs one cache line
without checking layout would invalidate the accounting.

## 4. Unequal native byte weights restore unbounded optimal recourse

The smallest counterexample has three line-metric positions 0,1,2. K0 at 0
has movement weight 2; K1 at 1 has weight 1; position 2 is empty. Shrink
capacity at 0 to zero. Directly moving K0 to 2 moves one identity and costs
4. Moving K0 to 1 and K1 to 2 costs 3 and moves two identities. Both costs
use the genuine metric |i-j|; no triangle inequality is violated.

**Theorem 3 (parameterized counterexample).** For every n>=2, let positions
be 0,...,n, put K_i at i for i<n, leave n empty, and give K_i weight n-i.
After shrinking capacity at 0, the unique minimum of

    sum_i (n-i) * |i-destination(K_i)|

moves all n identities, K_i -> i+1. Its cost is n(n+1)/2.

**Proof.** For each cut between j and j+1, the source prefix contains j+1
identities and the final prefix has only j slots. At least one identity
starting in 0,...,j must cross the cut to the right. Its weight is at least
n-j. Total line distance is the sum of the crossed-cut costs, so every
assignment costs at least sum_(j=0)^(n-1) (n-j). The successor shift attains
this bound. Equality requires that cut j is crossed only by K_j, the unique
least-weight source in that prefix, and no backward crossing. Therefore
each K_j crosses exactly its own cut and the optimizer is unique. QED.

This uses one placement class and genuine line geometry. Thus “metric”
alone does not recover the parent's constant optimal identity support when
the cost moves different-size inline values. An ultrametric already has a
three-location counterexample: d(0,1)=1, d(0,2)=d(1,2)=10, weights 100 and 1.
The chain costs 110; the direct move costs 1000.

Equal-size stable owning handles remove this *particular* obstruction: for
equal weights the direct line move costs n, equal to the full successor
chain, and positive per-line or per-handle overhead can prefer the direct
move. Handle storage still charges allocation, pointer chasing, directory
growth, fragmentation, and concurrency/reclamation. This is a representation
choice with a proved cost consequence, not a free speedup or novelty claim.

## 5. Even metric costs defeat a tempting finite-witness finder

The parent proves k+e representatives preserve a separable role objective.
Metric path costs are pairwise, so independent proximity ranking needs a
new proof. The following family refutes a natural proposed extension.

Fix any K>=1 and q=3 classes A,B,C. There is a start block S at coordinate
-(K+2), containing only B; K near middle blocks at coordinates 1,...,K,
each containing A,C; one far middle block at -(K+1), containing A,C; and an
anchor E at 0, containing A,B. Every old capacity equals its occupancy.
Grow E by one and insert fresh A. The only simple class path is

    new A into S; old B from S into M; old C from M into E.

Under the line metric its relocation cost is |S-M|+|M-E|. Every near middle
has cost at least K+4; the far middle costs K+2. But retaining the K middle
witnesses closest to E discards exactly that optimal far witness.

Thus **no fixed prefix size of witnesses ranked independently by distance
to the request anchor preserves this pairwise optimum**, even at fixed
q=3, with equal-size handles, no exclusions, and a line metric. The bound
is a failure of this specific finder, not a lower bound against all
geometric indexes. The original separable representative theorem remains
correct. A dynamic nearest-pair or composed-distance index would need its
own query, update, metadata, and physical locality charges.

## 6. Hardware meaning and measurements still required

An address interval is not a latency ruler. A cache line is a transfer and
coherence unit; physical page placement, cache residency, core ownership,
TLB state, prefetching, bandwidth load, and dependent versus independent
loads change the actual cost. Intel's [Memory Latency Checker documentation](https://www.intel.com/content/www/us/en/developer/articles/tool/intelr-memory-latency-checker.html)
explicitly separates loaded/idle latency, core-to-memory matrices and
cache-to-cache transfers, and uses dependent pointer reads for its latency
thread. AMD's [Ryzen CPU Performance Guide](https://gpuopen.com/learn/ryzen-performance/)
discusses cache-line alignment, sharing, memory access, and profiling.
Intel's [scaling guide](https://github.com/intel/optimization-zone/blob/main/hardware/scaling/README.md)
describes coherence messages for modifying shared lines. These primary
sources were opened on 2026-11-29; no universal numerical latency is taken
from them.

Line, tree and ultrametric objectives here are falsifiable geometry models.
The tree model is particularly useful for testing a hypothesized hierarchy,
but is not automatically a valid model of an actual machine's latency
matrix. A measured pair-cost matrix must be checked for the triangle
inequality before applying these theorems; a dynamic cache-state cost need
not admit one fixed matrix at all. Likewise, a smaller endpoint line set
need not mean lower wall time when a more expensive finder or a longer
instruction dependency chain selects it.

## 7. Executable evidence and scope

`verification/metric_oracle.rs` is an independent finite exact-identity
enumerator. It compares all legal native identity destinations with the
restricted path construction under multiple metrics and nonnegative line
activation objectives. For **every** exact endpoint it separately checks
that some restricted candidate has no larger transport distance or mover
count and has source and destination line sets individually contained in
the original sets. This stronger comparison tests the monotone-set premise
directly instead of relying only on five scalar objective examples. Its
finite physical model assigns one abstract line per block; multi-line
slot-level layouts are not enumerated. It also checks the weighted line/ultrametric
counterexamples and the metric nearest-anchor-prefix failure. The compact
receipt is `results/metric-oracle.json`; source and compiler hashes are
recorded by its invocation wrapper. Finite enumeration is a check of the
stated proofs, not a replacement for them.

No world-priority, general arbitrary-Key locator, concurrent publication,
TTL scheduler, persistence, or measured CPU advantage follows from this
note alone.
