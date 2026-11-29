# Internal independent review of MODEL.md

Review date: **2026-11-29**. Reviewer role: an internal mathematical-source
auditor who did not participate in deriving `MODEL.md` or writing its Rust
prototypes. This is independent within the current research session; it is not
external academic review or approval to merge a production implementation.

Reviewed model SHA256:
`eb98ca588c1ef28cb9a625f63729662f4bd2f53b284e0fc5673e521046a46d33`.

Checker SHA256:
`94d61e1b467f27898c99a966da4428eb3c33b12df944abf3d04b667ee176a4d9`.

## Verdict

No mathematical error was found in the RIR identity, its XOR specialization,
the stated eager-hint operation counts, the pending-delta correction, or the
one-hint-update characterization **under the stated restricted models**. The
packing argument is sound. The warning that its inequalities need not be
equalities is essential: the completely solved case `(k,d)=(3,1)` exhibits both
gaps, with packing upper bound 5, exact maximum group size 4, and exact minimum
number of groups 6 rather than `ceil(20/4)=5`.

These are finite verification results and an audit of the written elementary
proofs. They establish neither a new general dictionary lower bound nor a
production implementation's concurrency, lifetime, persistence, or hardware
performance. The novelty claims in `MODEL.md` are appropriately restricted.

## Reproduction and retained evidence

Run from the repository root:

```sh
python research/round2-complexity/scripts/verify_model.py
```

The checker uses only the Python standard library. The completed run used
CPython 3.12.14. It writes deterministic, compact JSON to
`evidence/model-checks.json` and `evidence/partitions.json`, including the source
hashes. It does not have a timeout-to-infeasibility path. A failed or interrupted
search is not reported as an impossibility result.

The partition evidence retains every invocation of each search, parent-call
indices, remaining vertex masks, remaining group budgets, outcomes, counters,
all legal nonempty groups for the nontrivial cases, failed-state certificates,
and positive witnesses. The checker separately validates a failed-state
certificate: every legal next group must lead to either a justified capacity
prune or another listed failed state with a strictly smaller budget.

The RIR evidence retains per-case coefficients checked, integer-coefficient
histograms and digests, complete GF(2) hint-response and correction masks,
per-query read counts, and per-update hint fanouts. No timing in the tool's
execution log is used as experimental performance evidence.

## 1. RIR: general argument and complete small-instance checks

For fixed `S,T`, a hint contributes to the coefficient of `x_T` precisely when
its indexing subset lies in `S` and is disjoint from `T`. The available elements
are therefore `S minus T`, of size `j(S,T)`. This gives the written truncated
alternating binomial sum. Its three cases are correct, including `j=0` and
`d=0`. Adding the stated far-slot correction leaves exactly the Kronecker
coefficient. Signed integer multiplication of elements makes this argument
valid in any abelian group; no division is required.

The Python implementation builds the hint incidence relation by actual subset
and disjointness tests. It does not generate the initial integer coefficients
using the collapsed binomial identity. An independent bitset XOR calculation
then verifies the GF(2) result. Set intersections also cross-check bitmask
Johnson distances.

Every basis input and every query were checked for every `1 <= k <= 5` and
`0 <= d < k`: **15 parameter cases and 338,396 coefficients per identity**.
The integer identity, XOR identity, and lazy-delta identity all passed. Because
these maps are linear, this is exhaustive over input basis directions, rather
than a random sample of values. The general proof is still needed for larger
parameters and arbitrary abelian groups.

| k | d | Stored hints H | Hint fanout F | Reads Q |
| --- | --- | --- | --- | --- |
| 1 | 0 | 1 | 1 | 2 |
| 2 | 0 | 1 | 1 | 6 |
| 2 | 1 | 5 | 3 | 4 |
| 3 | 0 | 1 | 1 | 20 |
| 3 | 1 | 7 | 4 | 13 |
| 3 | 2 | 22 | 7 | 8 |
| 4 | 0 | 1 | 1 | 70 |
| 4 | 1 | 9 | 5 | 42 |
| 4 | 2 | 37 | 11 | 28 |
| 4 | 3 | 93 | 15 | 16 |
| 5 | 0 | 1 | 1 | 252 |
| 5 | 1 | 11 | 6 | 131 |
| 5 | 2 | 56 | 16 | 141 |
| 5 | 3 | 176 | 26 | 51 |
| 5 | 4 | 386 | 31 | 32 |

`F` excludes the separately stored data-word update. `Q` excludes routing-list
reads and computations, as the model already states. The independently counted
Johnson layers have size `C(k,j)^2`. The `j=d+1` correction layer has coefficient
one, proving `Q>=2` for the specified eager representation. This does not bound
all representations or all CPU timings.

### Pending deltas

With stale hints and current far data, only the hint contribution of a pending
delta is missing. The written mod-2 coefficient is exactly that contribution.
The checker verifies this coefficient independently for all of the basis pairs
above. A concrete retained failure has `k=2,d=1`, query `{0,1}`, and a pending
unit update at `{2,3}`: stale hints plus current raw data return one although the
requested value remains zero. The delta correction changes the result to zero.
This validates the correction; it does not remove the cost of inspecting the
pending log or the eventual flush.

## 2. One-hint-update lemma

The necessity proof handles unrestricted exact decoders, including adaptive and
nonlinear ones. If a column is zero, a one-bit input change is invisible. If two
forbidden-to-each-other columns occupy the same hint, changing both bits is
invisible to the complete information available to the relevant query. An
adaptive decoder cannot distinguish two inputs with the same full allowed
observation. The column-weight restriction is what ensures no other hint
changes in the second argument.

For sufficiency, a query reads its unique group's parity and all other group
members. The group condition makes those raw positions legal. Its read count
is one hint plus `a-1` raw words, or `a` words for a group of size `a`. Updating
a data word changes exactly one nonempty hint. There is no issue from an empty
row, which can be discarded.

### Independent linear algebra and observation checks

For `k=2`, the checker enumerated **all 184,820 labelled matrices** with
column weights at most one and `H=0..6`. Both `d=0` and `d=1` were checked,
giving **2,217,840 individual query rank checks**. More than six nonempty rows
are impossible for six input columns; extra empty rows do not change recovery.

The rank check projects the hints onto the forbidden coordinates and asks
whether the requested unit vector lies in their GF(2) row span. This test is
computed independently of the grouping criterion. For `H<=2`, all 9,528
matrix/query cases also received an observation-fiber cross-check: enumerate
input vectors and search for two inputs with identical visible information and
different requested bits. A collision proves failure immediately; positive
cases inspect every input. There were no disagreements.

| H | Valid matrices, d=0 | Valid matrices, d=1 |
| --- | --- | --- |
| 0 | 0 | 0 |
| 1 | 1 | 0 |
| 2 | 64 | 0 |
| 3 | 729 | 6 |
| 4 | 4,096 | 96 |
| 5 | 15,625 | 780 |
| 6 | 46,656 | 4,080 |

The checker also retains an example **outside** the lemma's hypothesis:
invertibly mixing three complement-pair parities gives rows with masks
`[51,30,12]` in the six-vertex lexicographic order. All `d=1` queries remain
recoverable, but some columns have weight two. Thus the characterization must
not be restated for unrestricted linear hint matrices. No claim that this
example improves the optimum is made.

## 3. Packing bound and exact finite partitions

With `t=k-d`, two distinct codewords containing the same `t`-subset would have
Johnson distance at most `d`. Consequently the `C(k,t)` subsets contributed by
each codeword are disjoint among codewords, proving

`A(2k,2d+2,k) <= floor(C(2k,t)/C(k,t))`.

The checker explicitly verifies the absence of reused `t`-subsets in every
enumerated legal group. The cardinality and optimal partition are then solved
independently of that upper-bound formula.

| k | d | L | Packing bound on A | Exact A | ceil(L/A) | Optimal H |
| --- | --- | --- | --- | --- | --- | --- |
| 2 | 0 | 6 | 6 | 6 | 1 | 1 |
| 2 | 1 | 6 | 2 | 2 | 3 | 3 |
| 3 | 0 | 20 | 20 | 20 | 1 | 1 |
| 3 | 1 | 20 | 5 | 4 | 5 | **6** |
| 3 | 2 | 20 | 2 | 2 | 10 | 10 |

For `d=0`, all distinct vertices are compatible, so the entire universe is one
legal group and a nonempty universe needs at least one group. This proves the
optimum directly; the checker does not enumerate `2^20` subsets for `(3,0)`.
For `d=k-1`, complement pairs supply the matching upper bound for `H=L/2`.

### The nontrivial case `(3,1)`

There are exactly **270** nonempty legal groups: 20 singletons, 100 pairs,
120 triples, and 30 quadruples. The recursive enumeration was independently
cross-checked against all **1,048,575** nonempty vertex subsets.

There is also a short explanation for `A<=4`: interpreting triples as triangles
of `K6`, legality means no edge occurs twice. Five triangles would cover all
15 edges, but at each vertex they contribute an even degree, whereas `K6` has
degree five. A legal quadruple gives the reverse inequality.

The five-group search completed with 1,127 calls, 1,126 branches, 1,020 capacity
prunes, 17 failed-state memo hits, 90 expanded/exhausted states, and 1,083 unique
states. Its 90-state negative certificate was separately checked across all
1,126 outgoing choices. No timeout or heuristic failure is involved.

A second complete obstruction check used the fact that five groups covering
20 vertices must all be quadruples. All **142,506 = C(30,5)** selections of five
legal quadruples were tested; none covers the universe. The six-group search
then returned the following witness in seven calls:

| Group | 3-subsets |
| --- | --- |
| 1 | `{0,1,2}`, `{0,4,5}`, `{1,3,5}`, `{2,3,4}` |
| 2 | `{0,1,3}`, `{0,2,4}`, `{1,4,5}`, `{2,3,5}` |
| 3 | `{0,1,4}`, `{0,3,5}`, `{1,2,3}`, `{2,4,5}` |
| 4 | `{0,1,5}`, `{0,2,3}`, `{1,2,4}`, `{3,4,5}` |
| 5 | `{0,2,5}`, `{0,3,4}` |
| 6 | `{1,2,5}`, `{1,3,4}` |

In the lexicographic order of `combinations(range(6),3)`, its index groups are
`[[0,9,14,16],[1,5,15,17],[2,8,10,18],[3,4,11,19],[6,7],[12,13]]`.
These indices require the same ordering in Rust; a different subset order
must translate through the recorded actual sets, not reuse the numbers blindly.

The `(2,1)` and `(3,2)` positive searches used 4 and 11 calls respectively.
Their lower bounds already exclude smaller budgets, so no redundant searches
below those proved bounds were performed.

## 4. Coherence counterexample

The written mixed-publication example is valid under sequential consistency.
For query `{0,1}` and an update at `{0,2}`, the queried hints affected by the
update are `h_empty` and `h_{1}`. Publishing only the former before the query
makes the reconstructed answer one, even though the requested raw value was
zero throughout. The far complement slot remains zero. The checker retains
the exact observed hint values and the resulting wrong answer.

Individual atomic cells therefore do not make this multi-equation read a
coherent snapshot. The argument does not show that a particular synchronization
mechanism is mandatory; it shows that an implementation needs an additional
proved protocol. The native-value and per-record-expiry caveats also correctly
prevent promoting XOR-word recovery into a borrowed-value engine API.

## Remaining gates

The root researcher should differential-test the Rust implementations against
these independent equations and witnesses, verify the chosen subset ordering,
and check actual allocation and operation accounting. This review did not read
or approve Rust code, execute performance experiments, inspect unsafe code, or
review concurrent/persistent engine behavior. It does not satisfy a requirement
for independent external review before merging to the main branch.
