# Exact component costs and the price of removing one dependent hint

Issue #27; fixed parent `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
This is a scoped derivation for independent XOR words and fixed raw identities.
It does not inspect or execute the active #19/#22/#23/#24 searches.

## 1. Result and prior-art boundary

The incidence encoding itself is a classical graph/cycle-code construction.
Its erasure threshold is the graph girth. Removing one vertex row preserves
the information, and even the minimum stopping distance, as established in
the coding literature. The contribution here is a **charged, exact retrieval
cost** for this representation and a precise consequence for a dependent row:
one additional stored hint can asymptotically halve the worst retrieval cost
caused by inaccessible raw cells while keeping the maximum hint-update support
at two. An information-preserving sparse linear basis change cannot remove
this gap when the graph is 3-connected.

This is new within this repository's research record. A bounded literature
check does not establish worldwide priority for the cost corollary. In
particular, it would be incorrect to present vertex parity codes, redundant
parity checks, or Whitney rigidity themselves as newly invented.

## 2. Complete model and the two encodings

Let `Γ=(V,E)` be a finite connected simple `d`-regular graph, `d>=2`, with
`n=|V|`, `m=|E|=dn/2`, and girth `g`. Each edge `e` has an independent raw
word `x_e`. Every vertex has the parity

\[
y_v=\bigoplus_{e\ni v}x_e.
\]

The full representation stores all `n` hints. They have exactly one relation,
`XOR_v y_v=0`. The grounded representation fixes a vertex `o` and omits `y_o`;
it stores `n-1` independent hints. The parent evaluator represents this omission
by identifying `o` with its fixed ground. In the full representation the
parent ground is isolated. Both have precisely the same information rowspace.

A query target `s=uv` cannot read its own raw cell. A set `F⊆E\{s}` of other
raw cells is also forbidden; every remaining raw and every stored hint costs
one cell probe. There is no value-dependent side information, input promise,
retained transcript, or uncharged cached value. Availability is public query
input or explicitly stored metadata; its discovery cost is separate below.
Only completed sequential states are covered.

For a hint selection `S⊆V`, write `δ(S)` for the crossing raw edges. It is
feasible exactly when `s∈δ(S)` and `F∩δ(S)=∅`; additionally `o∉S` in the
grounded representation. Its exact support cost is

\[
C(S)=|S|+|\delta(S)|-1.
\tag{1}
\]

The final `−1` excludes the unreadable target. Recovery XORs the selected
hints and all raw cells in `δ(S)\{s}`. By the parent's independent-input
zero-transcript argument, minimizing (1) also gives the optimal worst-case
cost among exact deterministic adaptive decoders, not only fixed linear ones.

## 3. Pointwise component-cost theorem

Let `C_u,C_v` be the components containing the target endpoints in `(V,F)`.
Suppose `|F|<=f` and `g>=f+2`. Then these are disjoint trees. In the full
representation either component is eligible for selection. In the grounded
representation exclude the component containing `o`, if either does. Let

\[
k=\min\{|C|:C\in\{C_u,C_v\},\ C\text{ eligible}\},
\qquad R=(d-1)k+1.
\]

**Theorem G1.** If additionally `g>=R`, the exact optimum is `R`.

**Upper bound.** Choose an eligible component `C` of size `k`. Its forbidden
tree has `k−1` edges. An additional graph edge internal to `C` would create a
cycle of length at most `k`, impossible because `k<=f+1<g`. Hence
`|δ(C)|=dk−2(k−1)`. Substitution in (1) gives `(d−1)k+1`.

**Lower bound.** Every feasible `S` contains one endpoint component in its
entirety and excludes the other, so `|S|>=k`. If `|S|>=R`, its hint probes
alone cost at least `R`. Otherwise `|S|<R<=g`, so the graph induced by `S`
is a forest. If it has `c>=1` components then it has `|S|−c` internal edges,
and

\[
C(S)=|S|+d|S|-2(|S|-c)-1
     =(d-1)|S|+2c-1\ge(d-1)k+1.
\]

This treats disconnected selections, arbitrarily many forbidden components,
and complements of large selections. No assumption that an optimal support
is itself a single forbidden component is made in the lower bound. ∎

The girth bound is sufficient, not necessary. The theorem can be applied with
the actual `k`, even where a single uniform bound for all queries is excessive.

## 4. Exact worst cost for every target and forbidden subset

**Theorem G2.** Suppose `g >= (d−1)(f+1)+1` for an integer `f>=0`.
For all targets and all forbidden subsets of size at most `f`, the worst
optimal costs are exactly

\[
R_{\rm full}(f)=(d-1)\left\lfloor\frac{f+2}{2}\right\rfloor+1,
\qquad
R_{\rm omit}(f)=(d-1)(f+1)+1.
\tag{2}
\]

The bound implies `g>=f+2` since `d>=2`.

For the upper bounds, `|C_u|+|C_v|−2<=|F|<=f`, giving
`min(|C_u|,|C_v|)<=floor((f+2)/2)`. A component not containing the omitted
vertex always has size at most `f+1`. Apply G1.

For matching lower bounds, a nonbacktracking path of `f+1` edges is simple
because `g>=f+2`; such a path exists from any initial vertex since `d>=2`.
In the full case choose the target in its middle, and forbid its other `f`
edges. The two endpoint components then have balanced sizes with minimum
`floor((f+2)/2)`. For the grounded case start the path at `o`, choose its
first edge as target, and forbid its remaining `f` edges. The only eligible
endpoint component has `f+1` vertices. G1 makes both lower bounds exact. ∎

These are **complete-family** claims: the upper bounds cover every edge and
every permitted missing set. The matching lower witnesses do not substitute
for that coverage.

### Concrete smallest nontrivial degree-three example

Use Petersen vertices `0..9` and edges, in order,

```
(i,(i+1) mod 5), i=0..4;
(i,i+5), i=0..4;
(i+5,((i+2) mod 5)+5), i=0..4.
```

Here `n=10,m=15,d=3,g=5,f=1` meets the hypotheses. Ten hints give worst
cost **3**; any omitted row gives worst cost **5**. For omitted vertex zero,
target edge `(0,1)` and forbidden edge `(1,2)`, selecting hints at vertices
`1,2` reads three additional raw words. Restoring hint `y_0` allows selecting
only vertex zero and reading two additional raw words. The full matrices,
components, actual raw support and `q` witnesses are in `component-costs.json`.

An explicit infinite parameterized family is `C_n`, with `d=2`, `g=n` and
`0<=f<=n−2`; (2) holds throughout that range. For higher-degree graphs the
theorem is conditional on an actual generated graph and its verified girth.
It does not claim that arbitrarily large girth can be obtained with a small
number of vertices or free construction work.

## 5. Sparse linear compression is rigid on 3-connected graphs

Let `B` be the full incidence matrix of a simple 3-connected graph `Γ` on
`n>=4` vertices. Consider **any** binary matrix `A` with `n−1` rows such that

1. `rowspan(A)=rowspan(B)`; equivalently it preserves exactly all information
   in the old hints and has full row rank;
2. every column of `A` has weight at most two.

**Theorem G3.** The rows of `A`, after row permutation, are precisely the
vertex rows of `B` with one vertex row omitted. Consequently, for a graph
satisfying G2, every such compressed encoding has the grounded worst cost
in (2). Changing its sparse linear basis cannot retain the full-row bound.

**Proof.** Each nonzero column of `A` defines an edge between its two selected
rows, or between its one selected row and a ground vertex. Its graph `Γ_A`
has `n` vertices. Full row rank implies that every vertex is in the ground
component: a nonground component would give a nonzero all-ones left kernel.
Thus `Γ_A` is connected. The equality of rowspaces gives equality of kernels,
so the two graphs have the same cycle matroid on the **same labelled edges**.
There are no loops or parallel edges in `Γ_A`, because a zero or repeated
column would introduce a dependence of size one or two absent in `B`.

For completeness, the needed 3-connected specialization of Whitney rigidity
can be seen through minimal cuts. In a connected graph, a minimal nonempty
cut `D` whose deletion leaves all remaining edges in one cycle-matroid
component must be a vertex star: a minimal cut separates two connected sides,
and if both sides contain edges the remaining cycle matroid separates. In a
3-connected graph every vertex star has this property, because deleting the
vertex leaves a 2-connected graph. Hence the original `n` vertex stars are
intrinsically recognizable from the cycle matroid. Each becomes a vertex
star in `Γ_A`. The latter also has `n` vertices and distinct stars, so they
are exactly all its stars. This reconstructs the same incidence relation on
labelled edges. Its ground star is the one omitted row. ∎

This is a corollary/application of classical Whitney rigidity, not a claim
that the rigidity theorem is new. The new link here is to the exact charged
retrieval penalty of sparse information-preserving compression. Its escape
conditions are explicit: different information rowspaces, more than two
changed hint cells per raw update, more than `n−1` stored cells, a changing
representation with charged metadata, or nonlinear encodings are outside G3.

The finite checker exhausts all `168` invertible binary 3-by-3 basis changes
for `K4` and all `20,160` invertible binary 4-by-4 basis changes for the
five-vertex wheel. Exactly `24` and `120` preserve column weight at most two;
every accepted basis consists of vertex rows with one deletion. This is a
small independent test of the corollary, not a proof for larger graphs.

## 6. All costs, including dynamic availability

| Quantity | Full hints | One omitted row |
|---|---:|---:|
| Raw words | `m` | `m` |
| Hint words | `n` | `n−1` |
| Hint information rank | `n−1` | `n−1` |
| Maximum hint writes per changed raw | `2` | `2` |
| Total hint incidences over all raw coordinates | `2m` | `2m−d` |
| Encoding initialization | `2m` incidences | `2m−d` incidences |
| Exact worst query cells | `R_full(f)` | `R_omit(f)` |

The restored row adds one hint write on each of the `d` raw coordinates
incident to it. Thus only the **maximum** write support remains unchanged;
the average/aggregate write work increases. Given a new value, obtaining the
old raw value or receiving an XOR delta is separately charged. A raw cell
write itself is additional in both representations.

For a supplied graph, an availability change `F→F'` needs no change to `G`
or its hints. This is dynamically changing availability, not a theorem about
inserting arbitrary new keys or changing the graph. Storing arbitrary
availability as edge flags costs `m` bits, and each flag toggle writes one
metadata location. A compressed list is another option, with its own lookup
cost. These flags must not be relabelled free hints.

Given adjacency lists and constant-time flag access, discover endpoint
components by alternating their searches until one finishes. In the full
case this finds a smallest component using `O(dk)` metadata inspections and
`O(k)` scratch. In the grounded case, if the first finished component contains
the omitted vertex, finish the other; otherwise use the first. The total
work is still `O(dk)` for the selected eligible `k`. Stream its hint and
boundary raw supports; no per-query support catalogue needs persistence.
That statement charges metadata work separately from the data-cell optimum.
The finite checker uses full q enumeration instead, intentionally; it is not
an implementation of this local support-discovery algorithm.

This method avoids recomputing a global minimum cut in the certified regime.
It is justified by G1, not by an engineering optimization of the cut solver.
For graphs outside that regime the inherited solver remains the exact
evaluation tool and can detect a cheaper nonlocal support.

No concurrency, publication, TTL, borrowed native payload encoding, panic
staging, durability, arbitrary-key routing or complete-engine speed is proved.
XOR words are scalar metadata/data symbols; arbitrary Rust owned values are
not subjected to bitwise coding.

## 7. Failed extension and recovery commands

The girth/local-forest restriction cannot simply be removed. On `K4`, omit
vertex `0`, target edge `01`, and forbid edges `12,23`. The eligible component
is `{1,2,3}` with `k=3`. The false unrestricted formula predicts seven reads.
Those vertices induce an allowed triangle, and reading its three hints plus
raw edges `02,03` costs five. The independently enumerated optimum is five.
Each extra internal cycle can remove boundary raw reads; component size alone
therefore ceases to determine the optimum.

```sh
rustc +1.100.0 --edition=2024 -D warnings -C opt-level=2 \
  research/cross-track-audit/complexity/graphic_decoder.rs -o /tmp/graph27-decoder
python3 research/sparse-retrieval/graph/verify_component_costs.py \
  --binary /tmp/graph27-decoder \
  --output /tmp/component-costs-replay.json
```

The source fixes the complete finite family and bounds. It does not search
for a code for any protected Issue. Large generated input is transient;
the receipt retains hashes, family histograms, full representative witnesses,
and the negative control. `--binary` may be omitted to use only the independent
q and coefficient checker; then no Rust comparison is claimed.

## 8. Primary literature actually inspected

- G. Zémor, *On Cayley graphs, surface codes, and the limits of homological
  coding for quantum error correction* (2008), §2, including incidence
  matrices, cycle-code rank/girth, Petersen parameters and girth growth.
  [Author PDF](https://who.paris.inria.fr/Jean-Pierre.Tillich/publications_COCQ/surface.pdf).
- K. Haymaker and J. O'Pella, *Locally recoverable codes from planar graphs*,
  J. Algebra Comb. Discrete Appl. 7(1), 35–53 (2020), introduction and §2.
  [Journal PDF](https://dergipark.org.tr/en/download/article-file/852066).
  Their zero-syndrome edge code is related but differs from this systematic
  independent-raw-plus-stored-hints model.
- Y. Qi, C. Tang, H. Liu and L. Ma, *Binary Cycle Codes Have Optimal Stopping
  Redundancy*, IEICE E108-A(5), 764–768 (2025), introduction and Theorem 1.
  [Full text](https://globals.ieice.org/en_transactions/fundamentals/10.1587/transfun.2024EAL2062/_f).
  Deleting a row preserves its proved stopping/distance property. That does
  not say the charged number of stored hints and allowed raw cells read for
  a requested coordinate remains the same.
- F. V. Fomin and P. A. Golovach, *Kernelization of Whitney Switches*, ESA
  2020, §1, especially the edge-labelled 3-connected rigidity statement on
  page 2. [Primary paper](https://drops.dagstuhl.de/storage/00lipics/lipics-vol173-esa2020/LIPIcs.ESA.2020.48/LIPIcs.ESA.2020.48.pdf).
  This attributes the graph theorem to Whitney (1933) and its labelled
  3-connected specialization to Truemper (1980). The original Whitney paper
  was identified as DOI `10.2307/2371127`; the JSTOR endpoint did not expose
  its text here, so no full original-paper reading is claimed.

The complete graph-code and matroid literature has not been exhausted. These
references establish substantial prior art and the scope of the present
derivation, not a worldwide novelty certificate.
