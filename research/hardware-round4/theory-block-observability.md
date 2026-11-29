# Physical blocks, observable quotients, and local publication freedom

Research date: 2026-11-29 (Asia/Shanghai). Issue #32. This document gives
model-specific mathematical consequences and small exact checks. It does not
claim a hardware speedup, complete concurrent engine, or worldwide priority.

The parent row-space criterion is Issue #24 / #19 at
`6a6953abc6a8b16599e3af9fb6bd069d6e64a429`,
`research/round2-complexity/issue24/BOUNDARIES-AND-PRIOR-ART.md`, §2.
Its scalar formula must be changed before applying it to a physical block.
The proof technique is inherited; putting physical blocks into the model is
an explicit specialization, not the invention of observability or I/O models.

## 1. A block-observation theorem

Let x range over every vector in F^n. All matrices below are fixed independently
of x. The query must terminate and return Dx on every input, and Cx is already
available. There are finitely many physical blocks. Physical block j
contains the rows of R_j x and has nonnegative cost w_j. Reading a block reveals
all of these rows in this **block-transfer model**. Neither address metadata
nor a hidden transcript carries extra x-dependent information. Arithmetic and
the old summary are free only to isolate the transfer question.

Define

```
tau_blocks(C,D) = min sum_(j in S) w_j
  subject to row(D) <= row(C) + sum_(j in S) row(R_j).
```

The minimum over an empty feasible family is infinity: in that case no exact
decoder exists from the available observations.

**Theorem B1.** This is the exact optimum worst-case weighted block-access cost
of deterministic exact decoders, including adaptive nonlinear decoders.

**Upper bound.** Row inclusion supplies coefficient matrices expressing D as a
linear combination of C and the rows in the selected blocks. Read those blocks
and recombine their values. This nonadaptive decoder attains the objective.

**Lower bound.** Follow any exact decoder on x=0, and let S be the set of blocks
it accesses. For any z with Cz=0 and R_j z=0 for j in S, induction over the
adaptive execution gives the same complete zero transcript. Correctness implies
Dz=0. Thus the kernel of the stacked observed matrices lies in ker(D). Taking
annihilators gives exactly the row-space inclusion above. Nonnegative weights
make repeated accesses unnecessary for the minimum. The zero path alone costs
at least tau_blocks, establishing the worst-case lower bound. QED.

The same proof covers a vector D of simultaneous requested outputs. A list of
separate invocations with intervening writes is a different contract: observations
cannot be shared across changed input states without another proof. When Cx also
resides in memory, include its rows in ordinary charged blocks instead of treating
them as free. A data-dependent physical layout or constrained raw domain violates
the present fixed-matrix/full-domain assumptions and needs its own theorem.

The result does **not** make a cache-line fetch an instruction-free read of every
word. It determines a block support under a supplied address map. L1 hits, LLC
misses, conflict eviction, prefetch, NUMA, instructions, arithmetic, planning,
and serial dependence all require separate accounting. A real cache can already
contain a block, and can evict/refetch one during an operation. Consequently this
support is neither a measured miss count nor a wall-clock prediction.

## 2. Cell-optimal retrieval can be block-suboptimal

Take independent XOR scalars x0,x1,x2,x3, and readable hints

```
h0 = x0 XOR x1 XOR x2
h1 = x0 XOR x3
```

The query is x0, whose raw location is inaccessible. Other raws are readable.
With unit scalar costs, `{h1,x3}` is the unique two-cell optimum. No single
readable row equals the x0 functional. `{h0,x1,x2}` is another correct plan
using three cells.

Now put h0,x1,x2 in one physical block; put h1 and x3 in separate other blocks.
Keep inaccessible x0 outside these readable blocks. The three-cell plan touches
one block, and the two-cell optimum touches two. Both plans return exactly the
same x0 for every state. This is a real cost-model reversal, independent of any
timing result or input promise.

For a graph-code potential q, scalar cost has the additive form used in #19/#27.
Physical support instead has the form

```
sum_line w_line * [some required cell belongs to line].
```

An ordinary min-cut solver with the old per-cell weights does not optimize this
union objective. B1 still gives the correct feasibility criterion. Do not import
the old two-min-cut optimality claim without a new reduction. We do not assert
that every structured block problem is hard or that no graph reduction exists.

The exponential `block_oracle` in the checker enumerates block subsets and tests
row-space inclusion. It is a small-instance evaluator and a possible oracle for
testing a future constructor. Its preprocessing and search are charged; it is
not a claimed runtime retrieval algorithm.

## 3. One physical block per update changes the canonical locality bound

Let the logical state be an r-dimensional vector space U over F. A nonzero finite
set of legal generator directions V spans U. Every scalar amplitude along each
direction is allowed. A **canonical linear minimum-dimensional representation**
stores exactly r field symbols z=T x, where T is invertible. Partition these
symbols into fixed physical blocks with capacities b_1,...,b_k summing to r.
No other value-dependent persistent state, changing schema, free source array,
or deferred transformation is available.

**Theorem B2.** Such a representation can make every generator update change
at most one block if and only if V can be partitioned into V_1,...,V_k such that

```
U = span(V_1) direct-sum ... direct-sum span(V_k),
dim span(V_j) <= b_j.
```

Empty groups are allowed, though when capacities sum to r all capacity must be
accounted for by the spanning directions.

**Necessity.** Assign each v to the unique block containing its nonzero T v.
Different blocks have disjoint coordinate supports. If a sum of vectors from
the assigned spans is zero, applying T shows each block contribution is zero;
invertibility then makes each original contribution zero. The sum is direct,
each span has at most its block's dimension, and the directions span U.

**Sufficiency.** Choose a basis in each direct-sum component and concatenate
these bases. Coordinates in that basis give the required T and fixed block
placement. Each direction changes coordinates only in its component. QED.

Zero directions can be removed as no-ops; excluding them makes the unique-block
assignment unambiguous. The proof takes spans over the declared field. Its
negative coefficients are algebraic relations, not a requirement to execute
negative updates as an operation sequence. Indeed, any allowed nonzero scalar
amplitude along each generator already has the same support after T; allowing
every amplitude is a convenient explicit model premise. This is not a theorem
about a constrained reachable domain, arbitrary modules over rings with zero
divisors, nonlinear/history-dependent encodings, or changing block partitions.

**Circuit consequence.** Every minimally dependent set of generator directions
must lie in a single block. Otherwise a dependence splits into at least two
nonempty proper zero sums by the direct-sum property, contradicting minimality.
Thus directions joined by a chain of circuits cannot be separated. If such a
component has rank greater than every allowed block capacity, the canonical
one-block endpoint is impossible. This is elementary represented-matroid
decomposition, not a new general matroid theorem.

For the two coprime-period fold model in #24, assume the raw length is a positive
multiple of ab and every raw coordinate may be toggled. The Chinese remainder
theorem then supplies every residue pair, so directions are the reduced binary
incidence columns of K_(a,b), rank a+b-1. For a,b>=2, any two edges share a
four-cycle: disjoint edges complete a rectangle; adjacent ones use another
vertex on the common-endpoint side. That cycle is a circuit. All directions
therefore belong to one circuit component. A canonical minimum-dimensional
linear representation with single-block updates needs a block of at least
a+b-1 symbols. This conclusion does not depend on the latency of the decoder.

This is also a useful warning about the previous bit/probe bounds. With a=3,
b=4, the six-symbol quotient and seven-symbol redundant fold arrays can each
fit in one 64-byte line if the actual symbol is a u64, the allocation is aligned,
and no additional per-record fields cross that line. The six-versus-one scalar
read bound then does not imply six-versus-one line transfers. Instruction and
dependency costs can still differ. A GF(2) bit-packed representation has a
different block capacity again. Measure the actual representation's addresses
and size; do not use abstract field symbols as physical cache lines.

### A deliberate escape using representation redundancy

For a fixed linear decoder x=sum_j G_j z_j with independent physical blocks,
an update v is representable by changing only block j exactly when
v belongs to im(G_j). A **known** witness u with G_j u=v then supplies that
local change. This is an immediate linear-algebra equivalence. The spaces may
overlap, producing gauge freedom and extra representations of the same x;
the direct-sum obstruction no longer applies.

Here every tuple of block vectors is an admissible representation. If an
additional family invariant restricts tuples, membership in im(G_j) remains
necessary but is not sufficient: the selected local change must also preserve
that invariant. For example over GF(2), with decoder x=z1+z2 and admissible
tuples only {(0,0),(1,0)}, im(G2) is the whole logical space but block 2 cannot
perform a legal nonzero update. The closed layout family of #26 must therefore
be checked separately; its safe-successor condition cannot be inferred from a
linear image cover.

This states a concrete follow-up problem: construct small block image spaces
covering all required directions while simultaneously preserving cheap query
support and cheap discovery of j,u. Merely proving such a cover exists does not
provide that discovery algorithm. Unknown arbitrary updates, changing query
schemas, general native values and multiwriter publication remain outside B2.

## 4. Connection to #25, with an independent limit

At `35379f847c97405391c0cd38ada2b287a19476a8`, the fixed-group-cell construction
in `research/local-residual-publication/theory/FIXED_GROUP_CELL.md` has

```
A=[B|b_G], B p=b_G, B q0=r,
q_epsilon=(q0 XOR epsilon*p, epsilon), epsilon != 0.
```

Here B is a fixed tree incidence representation, p is binary, and the final
group cell must be written and sealed. The family has exactly one word of
kernel freedom. Choosing epsilon changes physical support without changing r.
This is compatible with the redundant-block escape above; it does not reduce
future logical information or turn the scalar decoder into a native V codec.

For a fixed physical address map, a line containing the final seal is always
written. Any line containing a p=0, q0!=0 word is also always written. Any other
line with p=1 words can be avoided exactly if every such word has the same q0
value epsilon; p=0,q0=0 words impose no constraint. A heterogeneous line cannot
be avoided by any epsilon. All-zero fixed lines are never written.

Consequently the extension from scalar mode selection is valid only after
classifying **whole lines**. A scalar most-frequent value is not necessarily a
maximum-saving line label. With fixed nonnegative line weights, cancellation
saves a line's weight once, and the nonzero epsilon of maximum total saving is
optimal for that stated support objective. The separate seal review gives the
combined store-plus-line formula. The checker here independently compares that
formula against direct supports, including seal/data co-location, mixed lines,
zero q0 coordinates, fixed writes and weighted lines.

These weights must be supplied independently of epsilon or acquired through
charged observations. An imaginary oracle revealing CPU sharer state is not
an online implementation. Fewer written lines do not themselves prove fewer
RFOs, invalidations, HITM events, fences, or elapsed cycles. Preparation of q0,
choice of epsilon, routing to f, metadata and atomic publication remain charged.
No multiwriter extension or generation reuse is proved by this optimization.

The local-seal theorem also requires `supp(Aq) intersect Q <= supp(A_column_f)`.
A decoding change that preserves final values but changes row footprints can
invalidate the seal coverage and double-collection proof. A #27 retrieval plan
cannot be substituted solely because it spans the same desired output: its
dynamic reads may omit the local seal or observe inconsistent generations.

## 5. Frozen finite validation plan

Before execution, freeze `tools/verify_block_observability.py` with these domains:

1. Four independent GF(2) raw bits; the five signals in §2; every set partition
   of those signals; three declared old-summary choices; fifteen nonzero scalar
   targets and three two-output targets; every block subset. Compare row-span
   feasibility with direct truth-table functional dependence on all 16 states.
2. On all those physical partitions, independently solve the complete adaptive
   decision tree for target x0 and compare its worst-case optimum with fixed
   block-subset enumeration. Retain the strict cell/block reversal.
3. Exhaust all invertible GF(2) transforms in four specified dimension-2/3
   direction families. Independently enumerate direction-to-block assignments
   and compare the direct-sum condition. Check the K_(3,4) rank and every
   edge-pair's common four-cycle; do not pretend to enumerate GL(6,2).
4. For one to four pre-seal cells, all binary nonzero p, every nonzero vector
   q0 of two-bit XOR symbols, every partition including the final seal, and
   epsilon in {1,2,3}, compare direct combined cost with the formula. Store
   coefficient is 2; line j has fixed weight 1+(j mod 3). These are all affine
   support cases in the declared small domain, not a Rust publication test.

The checker prints a source-hashed compact JSON receipt. It has no benchmark
timer and reports no hardware metric. The general theorems rest on the proofs
above. Exact finite success is evidence against small mistakes, not proof of
arbitrary parameters or worldwide originality.

**Completed check.** The frozen script ran successfully. The source-bound
receipt at `evidence/block-observability.json` contains 24,516 truth-table/span
comparisons, 52 full adaptive-tree comparisons, the declared complete small
transform cases and K_(3,4) witnesses, and 617,238 direct weighted-support
comparisons in 205,746 parameter cases. These separate domains are not added
together into a single coverage statistic. No hardware metric was measured.

## 6. Prior work and new work in this checkpoint

- [Natarajan Ramamoorthy and Rashtchian, ITCS 2020](https://drops.dagstuhl.de/storage/00lipics/lipics-vol151-itcs2020/LIPIcs.ITCS.2020.35/LIPIcs.ITCS.2020.35.pdf),
  systematic linear data structures and matrix rigidity: the parent #24 source
  already attributes its row-space/annihilator method to this line of work.
  B1 is a paid multirow/block specialization of that method.
- [Abubaker, Akbudak and Aykanat, author-hosted 2018 manuscript](https://www.cs.bilkent.edu.tr/~aykanat/lib/exe/fetch.php?media=tpds-nabil-2018.pdf),
  §§1,4 explicitly treat locality at the level of lines containing multiple
  vector entries and their shared access. Blocks and hypergraph support are
  established tools. Their static SpMV reordering result is not a theorem
  about concurrent state publication or adaptive exact retrieval.
- [Mazumdar, Chandar and Wornell, 2014](https://mazumdar.ucsd.edu/papers/JSAC-final.pdf),
  §II, relates linear update cost to generator support and local recovery to
  dual support. The sparse update/retrieval principle is established; no claim
  is made that the word or block versions originate here.
- The present work supplies the explicit cross-track block objective, the exact
  fixed-layout reversal, a canonical one-block discriminator for #24's fold
  family, and an independent validation of #25's weighted cancellation scope.
  These are research-program deductions. A bounded literature check does not
  establish fieldwide novelty. A new state-store algorithm still requires an
  efficient online construction and measured benefit under its full semantics.
