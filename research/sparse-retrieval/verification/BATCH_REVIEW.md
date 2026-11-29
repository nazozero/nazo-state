# Independent review and strengthened batch controls

Issue #27. This review addresses the root's new batch retrieval hypothesis,
not any live #19/#22/#23/#24 research. The independent verification sources are
`acceptance.py`, `batch_acceptance.py`, and `scalar_union_gap.py`.

## 1. Batch vector potentials: accepted within the stated model

Let the independent raw coordinates be `x`, fixed hints `Gx`, target set
`T=(t_0,...,t_{k-1})`, other forbidden raws `F`, and all remaining raws allowed.
No input promise, cached transcript or uncharged value-dependent metadata is
provided. Fixed nonnegative costs charge each distinct cell read once.

The proposed vector-potential formula is correct. Give each hint row a
potential in `GF(2)^k`, and ground potential zero. Along target edge `t_j`,
the endpoint difference must be `e_j`; along an edge in F it must be zero.
Each selected hint contributes its cost when its potential is nonzero; each
allowed raw contributes its cost when its endpoint potentials differ.

The full linear-algebra form does not depend on the graph: choose a matrix Q
with k rows. On target columns, `QG` must be the identity; on F, zero. Every
nonzero column of Q selects a hint, and every nonzero allowed column of QG
selects that raw. This combination computes all requested outputs.

For the converse, run an exact deterministic adaptive batch decoder on the
all-zero raw input. If any requested coordinate is outside the span of the
cells queried on that path, a kernel vector leaves every observed value zero
but changes at least one required output. The path and output are identical,
contradicting correctness. Thus every requested coordinate has a linear
expression in the zero-path cells. Collect these expressions as rows of Q.
Its union support costs no more than the path's total charge. The vector
construction realizes that support for every input. This proves exact equality
for deterministic worst-case cost, not just a linear-decoder upper bound.

No adaptive expected-cost, randomized, native-value or CPU-cycle conclusion is
claimed. An empty T is a separate trivial zero-read case; statements here use
`k>=1` and distinct target coordinates.

## 2. Two-output optimum already contains three-terminal cut

Take targets `(ground,a)` and `(ground,b)`. Their constraints force terminal
potentials `0,01,10`. Every other potential has one of `00,01,10,11`.
With zero hint cost, merging every `11` vertex into `00` cannot create a new
crossing edge, and therefore cannot increase cost. The optimum is exactly
the weighted three-terminal cut objective on allowed edges.

This reduction is sound. Its general NP-hardness conclusion must cite the
classical three-terminal cut hardness theorem; the finite checks here verify
only the concrete reduction and objective, not that external theorem.

### All cell costs can be one

The root's stronger reduction also holds. Start with an unweighted source
graph with three terminals, let `H=|V|-1`, and set `M=H+1`. For each source
edge create M distinct independent allowed raw coordinates with the same
graphic column. Add the two unavailable target coordinates as above. All raw
and hint costs are one.

For a potential assignment p the exact probe cost is

`M * (# crossing source edges) + (# nonzero hint potentials)`.

The raw copies are independent coordinates, so they cannot be collapsed into
one free aggregate. Their coefficients under any Q are identical: when the
edge crosses, all M coordinates must be cancelled separately. Relabeling
`11` to `00` does not increase either term. The unary term is in `[0,H]`,
strictly smaller than M. Consequently

`floor(OPT / M) = minimum three-terminal cut size`.

The construction has `2 + M|E|` raw coordinates and is polynomial. This
version uses allowed parallel raw columns; it does not prove hardness for
simple encodings without parallel columns, bounded raw count, or every
additional geometric restriction.

## 3. Cycle construction: exact batch support and its comparison boundary

Take a simple n-cycle, `n>=3`, with one independent raw per edge and one hint
per vertex containing the XOR of incident raws. Request a consecutive path of
k edges, `1<=k<n`; the complementary raw edges are readable. All costs are one.

Along the target path, vertex potentials are

`z, z+e_0, z+e_0+e_1, ..., z+e_0+...+e_(k-1)`.

These k+1 labels are distinct. At most one is zero, hence at least k hint
cells must be read. The endpoint labels differ, so the complementary allowed
path contains at least one crossing edge and contributes at least one raw
read. Set the first target endpoint potential to zero, propagate along the
target path, and set every remaining vertex to zero. This attains **k+1**.
It also works when `n=k+1`, where the complement is a single allowed edge.

For scalar target j numbered `1..k`, declare the other k-1 batch targets
unavailable. They form two constant-potential components of respectively
j and k+1-j target-path vertices. Exactly one component is selected. At least
one complementary raw edge crosses. Selecting the smaller component and
setting all other vertices zero attains

`1 + min(j,k+1-j)`.

The sum over independently charged scalar executions is quadratic in k,
while the joint optimum is k+1. **The scalar sum is not a lower bound on a
shared union of scalar supports.** Caching and combining scalar plans can
already share some reads. Section 5 gives a separate example proving that
even the best union of individually optimal scalar plans can be suboptimal.

Requesting every edge of the cycle is impossible: XORing all target edge
constraints gives zero on the left but the nonzero all-ones target vector
on the right. This is a strict boundary of the construction, not an anomaly.

## 4. Exact price of removing one redundant cycle hint

All n cycle hints have one linear redundancy: their XOR is zero. Remove the
hint at vertex g permanently, treating g as ground. Let the requested path
be vertices `v_0,...,v_k` and suppose the k target edges are consecutive.

The exact joint unit-cost optimum is

`k+1 + [g is strictly interior to the target path AND n>k+1]`.

**Lower bound.** The path still has k+1 distinct vector labels. If g belongs
to it, g is its unique zero label, and the other k labels charge k hints.
If g is outside, at most one path label is zero, again charging at least k.
The complementary path joins distinct labels, requiring at least one raw.

When g is an interior target-path vertex, its zero label forces the two path
endpoints to be distinct and nonzero. If at least one vertex lies outside the
target path, the complementary path has an internal vertex. There are only
two possibilities. If all its internal labels are zero, both boundary edges
cross, giving two raw reads. If any internal label is nonzero, at least one
additional hint is read and the path still needs a crossing, again giving
an additional cost of at least two. Thus the optimum is at least k+2.

**Upper bound.** If g is outside or at a target endpoint, set one target
endpoint to zero, propagate the required target basis vectors, and set the
remaining complement labels to zero. This costs k hints plus one raw. If g
is interior and outside vertices exist, propagate from g and set every
outside vertex to zero; it costs k hints plus two raws. If `n=k+1`, there
are no outside vertices, and the single complementary edge costs one.

This removes one hint symbol and removes one hint modification from each raw
update on either edge incident to g. Those two edges now touch one hint;
all other edges still touch two. Ordinary raw overwrites and the old-value
or supplied-delta requirement remain. Worst-case hint modifications over all
coordinates are still two. The theorem gives an exact representation/read
tradeoff; it is not an engine performance claim or a new globally credited
coding technique.

For a permanently declared target interval with an outside vertex, choosing
g outside preserves the optimum while removing the redundant hint. For
moving intervals, the +1 condition precisely describes when that fixed
choice costs an extra read. No per-query re-encoding is being hidden.

## 5. Strict gap: individually optimal scalar plans cannot attain joint optimum

The bounded search found the unit-cost encoder

| Cell | Contents |
|---|---|
| y0 | x0 XOR x1 |
| y1 | x0 XOR x2 |
| y2 | x1 XOR x3 |

Equivalently `H=3`, `L=4`, columns `[3,5,2,4]`. Targets are x0 and x1;
x2 and x3 are available. The other target remains forbidden during either
individual scalar decoder.

Every scalar coefficient vector was enumerated:

| Target | Decoder | Cost | Scalar status |
|---|---|---:|---|
| x0 | y1 XOR x2 | 2 | unique optimum |
| x0 | y0 XOR y2 XOR x3 | 3 | feasible |
| x1 | y2 XOR x3 | 2 | unique optimum |
| x1 | y0 XOR y1 XOR x2 | 3 | feasible |

The unique pair of individually optimal plans reads
`{y1,x2,y2,x3}`, four cells. A joint plan reads only `{y0,y2,x3}`:
first recover x1, then x0=y0 XOR x1. It costs three.

Three is optimal. The independent complete vector-potential enumeration and
truth-table decision-tree DP both return three. Alternatively, if two linear
observations recovered the two independent targets, their two-dimensional
row span would be exactly `span(x0,x1)`. Each of the two observations would
then individually have zero x2/x3 coefficients. Among readable cells only
y0 has this property, so two observations are insufficient. The zero-path
span argument extends this lower bound to deterministic adaptive decoders.

The search exhausted all graphic matrices with `H=2,L<=4` and `H=3,L<=3`
before the first H3,L4 witness. It did not search H5 or any original matrix
existence problem. With H=2 and two recoverable independent targets the
coefficient row for each scalar target is unique, so no individual-choice
gap can occur regardless of the number of additional raw coordinates.
This is a minimal-hint separation; no global novelty claim follows.

## 6. Independent finite receipts

`batch-receipt.json` records:

- 1,252 complete small two-target comparisons of vector enumeration and
  independent exact adaptive DP: `H=1..3`, `L=2,3`, all nonzero graphic target
  columns, zero/repeated other columns, all forbidden choices, unit and
  nonuniform zero-inclusive costs.
- 11 ungrounded cycle cases, `n=3..6`, `k<=3`, including `n=k+1`.
- 51 grounded cycle cases over the same range and every removed vertex.
- 729 nonnegative cost assignments on all K4 edges for the three-terminal
  reduction, with three complete adaptive truth-table examples.
- All 64 simple source graphs on four vertices for the all-unit parallel
  construction, using complete label and raw-coordinate coefficient checks.
  These have up to 26 independent raw coordinates; no huge truth table was
  executed or claimed for them.

`scalar-union-gap.json` retains every feasible scalar coefficient vector of
the found encoder, the exact joint witness, DP result, search budget/counts,
and deterministic stream hash. No timings were collected. These are finite
checks of the stated algebra and model boundaries, not a proof-kernel
formalization, concurrent history check or hardware benchmark.

```sh
python3 research/sparse-retrieval/verification/batch_acceptance.py
python3 research/sparse-retrieval/verification/scalar_union_gap.py
```

The proofs above are separate from the finite enumeration. They generalize
the validated patterns only under their explicit hypotheses.
