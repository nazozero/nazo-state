# Two changes per update, three unavailable coordinates, and optimal sparse capacity

Status: new derivation and algorithm within Issue #27; based on classical gain
graphs and nonbinary cycle-code mathematics. No global novelty claim. This is
a mathematical scalar retrieval construction, not an implementation of a
native-value state engine.

## 1. Model and notation

There are `L` independent raw symbols `x_e` over a finite field `K` and `H`
hint symbols `y=Gx`. Each raw coordinate has a fixed public typed identity;
the target raw cell and a set `F` of other raw cells may not be read. All hints
and every remaining raw cell are available, at unit cost. No previous value
transcript, value-dependent selector, or uncharged persistent state is used.

An overwrite supplied as a nonzero field delta changes the raw cell and
`wt(G_e)` hint cells. Obtaining the old value for a replacement, field
arithmetic, and all address routing are separately charged. Equal widths are
used in comparisons: an XOR-only coefficient matrix is compared on the same
`K`-symbol cells, not against narrower raw bit cells.

Recoverability for every target and every `|F|<=r-1` is equivalent to every set
of at most `r` columns being linearly independent. Indeed, recovery fails iff
`G_s` is in the span of forbidden columns: that gives a kernel ambiguity on
the unavailable coordinates. Conversely a separating linear functional
annihilates `G_F` and has value one on `G_s`, giving an exact recovery identity.
This equivalence permits arbitrary deterministic nonlinear/adaptive decoders;
indistinguishable full available observations prove impossibility.

## 2. Field-size-independent sharp upper bound for three unavailable raws

**Theorem A.** Let `H>=3`, every nonzero column of `G` have weight at most two,
and every set of at most three columns be independent. Then

\[
L\le H(H-1).
\]

More precisely, if exactly `s` row coordinates have a singleton column,

\[
L\le H(H-1)-s(H-2).
\]

**Proof.** There is at most one projective singleton per row. A row pair with
no singleton endpoint supports at most two columns, since three vectors in
two coordinates are dependent. A pair with one singleton endpoint supports
at most one column, since two such columns together with that singleton are
three vectors in two coordinates. A pair with two singleton endpoints
supports no column. Therefore

\[
L\le s+2\binom{H-s}{2}+s(H-s)
 =H(H-1)-s(H-2).
\]

The bound counts columns, not distinct field vectors: scalar multiples already
violate pair independence. No assumption about gains, decoding, or field size
is needed. This is only a bound for fixed linear, weight-two encodings.

## 3. Attainment by avoiding only short balanced cycles

Use hint vertices `0,...,H-1` with no extra ground. For every pair `u<v`, store
two raw coordinates with columns

\[
g_{uv,b}=e_u+a_{uv,b}e_v,\qquad b\in\{0,1\},\ a_{uv,b}\in K^*.
\]

The following construction and implementation use characteristic two. Over
another characteristic replace `+a` by `-a`; all proofs use the gain ratio
`q_u/q_v=a` and are identical after that sign convention.

Choose the gains in a fixed pair order. A new gain on `(u,v)` must differ from
the already chosen gain on the same pair. For each third vertex `w`, reject
the gain equal to the product of the gain ratios on any already present
two-edge path `u-w-v`. There are at most four such paths per `w`. Thus at most

\[
4(H-2)+1
\]

nonzero gains are forbidden. If `|K|-1>4(H-2)+1`, a gain always exists.
Equivalently `|K|>=4H-5` suffices for integer field cardinalities. GF(256)
suffices for every `3<=H<=65`.

**Theorem B.** The construction attains `L=H(H-1)` and every set of at most
three columns is independent.

**Proof.** Equal-pair columns are nonproportional because their gains differ.
For three edges on at least four vertices, a leaf row removes an edge and
reduces independence to the preceding case. A three-edge configuration on
three vertices is either a double edge plus one other edge (again remove a
leaf), or a triangle. A triangle is dependent exactly when its cyclic gain
product is one; the last chosen edge excluded precisely that value. Three
edges on two vertices cannot occur. These exhaust all supports. Theorem A
makes the capacity sharp in the stated class. ∎

Only triangles and parallel pairs are constrained. This is less work than
requiring an antivoltage on *every* cycle, and is sufficient for exactly the
declared availability guarantee. The incremental gain choice preserves old
coefficients: adding a coordinate never requires recoding existing hints,
although initialization of the new raw value changes its two incident hints.
Adding more hint vertices is covered only while the chosen field and maximum
capacity bound remain valid; it is not an unbounded fixed-field theorem.

## 4. A decoder with a three-hint certificate

For `|F|<=2`, form the tiny graph of forbidden columns. The homogeneous
constraint for an edge `(u,v,a)` is `q_u=a q_v`. In a tree component a nonzero
potential is determined by one scalar and is nonzero at all its vertices.
A parallel pair with distinct gains forces both endpoint potentials to zero.
There are no other cyclic forbidden components.

Try the component containing either target endpoint. Propagate a seed value
one along its at most two forbidden edges. Reject an inconsistent component.
Set every other vertex potential to zero. If its target coefficient is
nonzero, scale the whole component so `q*g_s=1`. At least one attempt succeeds:
otherwise every homogeneous solution would annihilate `g_s`, contradicting
the three-column independence theorem. The selected component has size
`k<=3` and contains no value-dependent information.

Now return

\[
x_s=\sum_{v:q_v\ne0}q_vy_v
      -\sum_{e\notin F\cup\{s\}:qg_e\ne0}(qg_e)x_e.
\]

The sign is `+` in characteristic two. Each coefficient of a forbidden raw
cell is zero. The support contains at most three hints. Enumerate only edges
incident to these vertices; for edges with two selected endpoints, use one
fixed endpoint-order rule to emit it once. No full-matrix scan or per-query
lookup table is needed.

**Theorem C.** At unit cell costs the resulting decoder uses at most `6H-12`
probes for `H>=3`, including hints and allowed raw cells.

**Proof.** For `k=1`, at most `2(H-1)` incident columns are nonzero, one of
which is the target. The cost is at most `1+2(H-1)-1=2H-2`.
For `k=2`, a successful nontrivial forbidden component is one forbidden edge;
the double-edge component is inconsistent. There are `4H-6` incident columns,
at least one vanishes by that forbidden edge, and the target is excluded from
raw reads. The cost is at most `2+(4H-6)-1-1=4H-6`.
For `k=3`, the component is a two-edge tree. There are `6H-12` incident columns,
at least two vanish, and the target is excluded. Hence the cost is at most
`3+(6H-12)-2-1=6H-12`. The first two bounds do not exceed the last for `H>=3`.
More zero coefficients may improve the actual cost. ∎

With two forbidden raw cells, a path whose target closes an unbalanced
triangle can require all three potential vertices. This is a constructive
upper bound, not a claim of exact optimality for every query. The parent's
binary minimum-cut theorem cannot be used to optimize nonbinary gains.

## 5. Strict separation from XOR-only weight-two coefficients

An XOR-only weight-two matrix on `H` hints corresponds to a simple graph on
`H+1` vertices including ground. Pair independence forbids parallel columns;
triple independence forbids triangles. Mantel's classical theorem therefore
gives the sharp bound

\[
L_{\mathrm{XOR}}\le\lfloor(H+1)^2/4\rfloor.
\]

Balanced complete bipartite incidence attains that bound. On the same
GF(256)-symbol cells, the gain construction holds `H(H-1)` coordinates:
`6 vs 4` for `H=3`, `12 vs 6` for `H=4`, and `56 vs 20` for `H=8`.
The ratio tends to four when the field is permitted to grow with `H`.
For fixed GF(256) the stated finite capacity range ends at `H=65`; it is
incorrect to take that fixed alphabet to an unbounded asymptotic limit.

This is a separation of availability/capacity in the specified coefficient
classes. It neither proves a smaller total byte footprint once coefficient
metadata is counted nor beats direct one-probe reads when the target is
available. General linear and nonlinear codes are outside Theorem A.

## 6. Costs and dynamic availability

| Resource | Explicit charge |
|---|---|
| Raw data | `H(H-1)` field symbols |
| Hints | `H` field symbols |
| Fixed gains | One nonzero field element per raw coordinate, `O(H^2 log|K|)` bits; value-independent but not free |
| Logical identity | Typed `(u,v,b)` coordinate; arbitrary-key routing is not supplied |
| Gain construction | `O(H^3)` field operations plus candidate choice; general-field marking costs must also count the alphabet or use an ordered forbidden set |
| Encode from raw | `O(H^2)` field operations |
| Nonzero delta update | Exactly two hint changes and one raw change; old raw read needed if a delta is not supplied |
| Availability-change metadata | Caller supplies at most two forbidden typed coordinates; no hint or gain changes |
| Decoder setup | At most two tiny component traversals and a constant number of field operations |
| Support discovery and decoding | `O(H)` field operations / inspected incident coefficients; at most `6H-12` data-cell probes |
| Plan storage | Generated at query time; materializing the support needs `O(H)` temporary entries, streaming needs `O(1)` cursor/potential state |

Field operations are not CPU cycles. Polynomial-basis multiplication in the
prototype uses bounded byte operations; variable field widths add their own
bit complexity. The generator's fixed-coordinate table can be laid out by
pair arithmetic; an implementation storing adjacency/endpoint arrays pays
their actual size too.

For a sequence of arbitrary raw updates and arbitrary `|F|<=2` availability
changes, the same `G` remains valid after every step. Queries depend only on
current values and the current small forbidden set. There is no transcript
history or cumulative repair debt. This is sequential, completed-state
closure. It proves neither coherent publication during partial hint writes
nor concurrent access, crash durability, TTL, or native borrowed payloads.

## 7. Explicit boundaries and failed stronger claims

1. **Four unavailable raws are not guaranteed.** The two columns on `(0,1)`
   and the two on `(0,2)` are four vectors in three rows. They are dependent,
   although every triple is independent. Thus all four targets fail when the
   other three in this set are unavailable. This is an unavoidable obstruction
   for the attained support layout, not an implementation defect.
2. **Adding a singleton is not free redundancy compression.** A singleton at
   row zero together with the two `(0,1)` columns is dependent. Theorem A
   quantifies the exact capacity sacrifice forced by singleton rows.
3. **Different gains matter.** Duplicating a gain makes a two-column ambiguity;
   merely duplicating the same XOR edge does not produce this construction.
4. **A cheap certificate does not imply minimum read cost.** Our local
   certificate may use more cells than a globally optimized nonbinary decoder.
   Exact finite support enumeration measures that gap separately.
5. **Coefficient space is real overhead.** The feasibility separation alone
   does not make the complete representation smaller than a binary code.

## 8. Prior-art boundary

Canonical matrices with two nonzeros per column from multiplicative gain
graphs, balanced-cycle dependence, and nonbinary cycle codes are established
mathematics. Sources inspected for this derivation:

- Funk, Pivotto and Slilaty, *Matrix representations of frame and
  lifted-graphic matroids correspond to gain functions*, arXiv:1609.05574v5
  (2022), Section 1.1, canonical frame matrix definition:
  <https://arxiv.org/pdf/1609.05574>.
- Zaslavsky, *Biased Graphs. VII. Contrabalance and Antivoltages* (2007),
  Introduction and existence/construction sections. Avoiding balanced cycles
  through edge labels is prior art, including finite-field representability:
  <https://people.math.binghamton.edu/zaslav/Tpapers/bg7.pdf>.
- Han, Li and Chen, *Minimum Distance Optimization with Chord Edge Growth for
  High Girth Non-Binary LDPC Codes* (2020), Sections 1–3. Incremental coefficient
  selection to give cycles full rank is prior art:
  <https://doi.org/10.3390/electronics9122161>.

The contribution claimed here is the proved task-specific combination of the
sharp `H(H-1)` capacity bound, a sufficient linear-size alphabet condition,
the three-hint/linear-read decoder, and update/availability accounting with
independent executable checks. This bounded source check does not establish
that any of those propositions is absent from the broader coding literature.
