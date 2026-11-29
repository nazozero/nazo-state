# Issue #24: future information, local representations and exact update costs

Research date: 2026-11-29, Asia/Shanghai. Status: **ACTIVE**.

This continuation inherits the reviewed #19 results at C13
`2b4febf6b64767eca4e4682d3c9323e07433247f` and adds parameterized mathematical
constructions, exact counterexamples, independently reviewed proofs and three
small sequential Rust witnesses. It does not conclude the research program.
The current branch remains `research/round2-complexity-20261129`.

The main advance is a sharper separation of five costs: information needed
for legal future observations, redundancy needed for local updates, source
traffic needed to learn a changed summary, query access to the chosen
representation, and work imposed by materializing or normalizing that
representation. A rank count alone does not determine the other four.

## 1. What the future actually distinguishes

`FUTURE-OBSERVABILITY.md` defines the future-observation equivalence relation
using the complete legal update language. Its linear mode closure is the
familiar observable quotient; the report explicitly credits realization and
automata theory. For bilinear forms h_l=x^T A_l y and additive inputs Bu,Cv,
the exact finite future signature consists of the present h_l and the two
derivative arrays B^T A_l y and x^T A_l C. The fixed mixed matrices
B^T A_l C determine all additional second-order effects.

When every B^T A_l C is zero, the derivative matrix is invariant over the
entire compatible two-factor orbit. A single output basis can therefore be
chosen for that orbit; its changing coordinates have the rank of the fixed
derivative image. Its basis description and any source-dependent choice are
still charged. Future update contracts, rather than current query rank alone,
determine what can be safely discarded.

For full cyclic-product coefficient queries with arbitrary ordinary point
increments on both factors, future behavior distinguishes both complete raw
factors. An increment at x_0 reveals every coefficient of y by subtracting
the previous product; an increment at y_0 similarly reveals x. Thus raw point
queries need not be present for this conclusion. A quotient that stores only
the current product or its small compatible residual is insufficient for
that unrestricted interface.

This negative result does not forbid structured current representations.
It says which logical distinctions the exact fallback must preserve. The
constructions below retain them through high arrays, current defects or
explicit backgrounds instead of a growing history of operations.

## 2. A periodic core with sparse current defects

`SQUARE-ZERO-CONVOLUTION.md` starts from characteristic two and a cyclic
length 2q. Writing epsilon=1+z^q gives epsilon^2=0. Split the factors into
low/high halves and define sx=x0+x1, sy=y0+y1. Then

    xy = sx*sy + epsilon*((x1*sy+sx*y1) mod (z^q-1)).

The first product is ordinary and retains its upper-half carries. Confusing
it with a length-q cyclic product gives an explicit small counterexample.
The first witness keeps x1,y1 and the current nonzero sx,sy, using support
size rather than past event count to control lazy coefficient queries.

`PERIODIC-QUOTIENT.md` replaces the zero background by a dense periodic one.
For d dividing q, let G_d=1+z^d+...+z^(q-d), and write

    sx=alpha*G_d+dx,       sy=beta*G_d+dy,
    c=(beta*x1+alpha*y1) mod (z^d-1).

The identity G_d*(z^d-1)=z^q-1 makes the background residual exactly G_d*c.
If alpha,beta are not both zero, its rank is d, and the c representation has
one-coordinate update influence and one-coordinate coefficient access.
This is a simultaneous dimension/update/query result for that subsystem.

The complete state also keeps 2q high values and sparse current defects.
With Dx,Dy nonzero defects, a full coefficient query uses one c read,
Dx+Dy high-value reads and Dx+Dy+min(Dx,Dy) support visits, plus at most
min(Dx,Dy) balanced-map searches. All ordinary carries remain in the formula.
One arbitrary low/high pair mutation touches at most two dense scalar
locations and one map entry. Equal paired deltas leave the defect map alone.
The scalar-value count is 2q+d+Dx+Dy+2, before keys/nodes/index metadata.

At d=1 with nonzero fixed backgrounds and zero defects, the low/high
differences can be dense while one coefficient still reads one aggregate.
Both high arrays may be arbitrary. General updates can create dense defects;
correctness persists and the cost grows with current support. This is a
parameterized useful regime, not a uniform win over every direct method.

## 3. Changing a summary: missing dimension and necessary traffic

`BOUNDARIES-AND-PRIOR-ART.md` proves the exact systematic-read condition

    row(D) subset row(C)+span{e_i : i in I}

for reconstructing Dx from the supplied old Cx and raw coordinate reads I.
The zero-input execution-path argument permits adaptive addresses and nonlinear exact
decoding. Optimal general planning can contain a classical coding problem;
a rank deficit of one can nevertheless require arbitrarily many raw reads.
The report separates that planning issue from already available sparse plans.

`PERIODIC-TRANSITIONS.md` identifies a tractable structural class. If old
summaries are weighted sums on disjoint blocks, normalize each target matrix
column by its old nonzero coefficient. An optimal plan leaves unread a
maximum-cost class of equal normalized columns in each old block and reads
the rest. A two-coordinate perturbation proves necessity; completion from
the remaining old sum proves sufficiency. The rule works over every field
and with arbitrary fixed nonnegative probe costs.

For fixed factor coefficients, changing periodic aggregate length d to e,
both dividing q, gives g=gcd(d,e) and

    missing information delta = e-g,
    minimum new raw reads tau = v*q*(1-g/e),

where v counts active raw factors, one or two. Old aggregate reads, planning,
arithmetic and e output writes are separate costs. A direct optimum reads
new bins g through e-1 and obtains the other g bins by subtracting them from
old modulo-g totals, with O(d+e+tau) arithmetic. No generic sparse search is
needed for this class.

Even d=1,e=2 has one missing field value but v*q/2 necessary raw reads.
Changing the explicit defect template can additionally touch
q/d+q/e-2q/lcm(d,e) positions per active background. The optimum for aggregate
traffic is therefore not an optimum for the whole representation transition.

## 4. Compatible frames beyond isolated scalar examples

`SPARSE-COMPATIBILITY.md` uses the boundary/coboundary maps on a two-dimensional
torus. `HIGHER-DIMENSIONAL-FRAMES.md` proves the general family on
(Z/LZ)^d with d>=2, L>=3 and N=L^d, over every field. Let B=partial_2 and
C=partial_1^T. The chain identity and translation equivariance give

    B^T T_s C = 0     for every translation s.

Represent x=X+B*a, y=Y+C*b. Each elementary face/vertex update changes one
potential. Raw edges decode from a background value and a constant number of
potentials at fixed d. Every translated bilinear observation has the exact
form

    H_s = c_s + sum p(t)*a(t-s) + sum q(t)*b(t+s),

with p=B^T Y, q=C^T X and c_s=X^T T_s Y. Sparse backgrounds give sparse
templates; arbitrary native fallback updates and local frame transfers have
explicitly charged support costs. Transfers return to the same schema and
do not append a pending-transform history.

An explicit tensor split of the circle complex proves, without dividing by
L or N,

    rank(B)=(d-1)N-d+1,       rank(C)=N-1.

The two independent logical factors therefore have dN-d varying dimensions.
There are M=(binom(d,2)+1)N distinct projective update directions. A fixed
array of finite-field cells needs at least M cells for all those updates to
change at most one cell; the potential frame attains M. The excess over the
logical information dimension is binom(d-1,2)N+d. In three dimensions it is
N+3, not a constant gauge penalty.

Two further examples prevent false generalizations. Two divergence charges
can require a graph-distance number of nonzero explicit edges. Moving the
endpoint of a particular canonical path by one raw edge can require an
Omega(L)-cell repair to its explicit face potential, even after choosing
the best gauge. These are exact bounds for the stated materializations.
Implicit paths or a different joint representation remain valid research
directions.

## 5. Future coefficients can remove otherwise necessary maintenance

`ACTIVE-COEFFICIENTS.md` separates genuine logical bulk mutations from a
representation-only change of background. A supplied bulk x0+=delta*G_d
can be represented by alpha+=delta with no defect changes. Preserving the
same raw x while changing alpha instead requires compensating defects.

For current coefficient row t=(beta,alpha) and legal additions from a fixed
subspace W, the exact future mixture span is P=span(t,W). If its rank is r,
the background subsystem has exactly Q^(rd) future classes over F_Q. A
basis of P gives rd retained values, unchanged by coefficient-only updates.
For unrestricted independent coefficients r=2, retain the separate folds
X=x1 mod(z^d-1) and Y=y1 mod(z^d-1). A genuine one-factor bulk mutation
changes one coefficient parameter, and a core query reads at most two folds.

This avoids maintaining a current c=beta*X+alpha*Y array after every
coefficient change. The larger future signature is the reason the change
can be local. Keeping only the current c may require q missing raw reads
and d output changes when an independent coefficient is activated. The
source-free necessity applies exactly to the declared aggregate subsystem;
retained raw arrays can always trade reconstruction work for metadata.

The full cyclic extension preserves arbitrary point updates and current
defects, paying 2q+rd+Dx+Dy+2 scalar values plus its declared metadata. It
includes ordinary carries and the simultaneous bulk mixed term. This is
proof-only algorithm development after C17, not an executed Rust feature.

## 6. Some unobservable encoding freedom is necessary for local updates

`ONE-WRITE-EQUALITY.md` strengthens the earlier slot count. For r-dimensional
logical state over F_Q, suppose M distinct projective directions span the
state and every nonzero amplitude along each direction is a legal update.
All persistent state is counted in fixed Q-valued cells. A one-cell-change
representation with reachable physical set A must satisfy

    |A| >= Q^M,
    average representations per logical state >= Q^(M-r).

This holds even if the implementation has more than M cells. The proof
combines the M(Q-1) distinguishable successors required at every physical
state with the classical Hamming induced-degree bound

    average internal degree(A) <= (Q-1) log_Q |A|.

A self-contained conditional-entropy proof is supplied. Equality requires
A to be an M-dimensional coordinate face, whose decoder is a locally
bijective Hamming-graph covering. All logical fibers then have exactly
Q^(M-r) representations. The linear generator-coefficient frame attains
these bounds without retaining an operation list.

Thus M>r excludes a canonical one-write encoding, even with extra slots.
This is a necessary amount of bounded internal freedom under a precise
locality requirement. It is not information future observations distinguish,
and it does not require memory to grow with the length of history.

If every set of at most four distinct generator directions is independent,
any optimal one-write decoder must be a fixed generator frame, up to a
coordinate permutation and independent symbol permutations. The proof uses
triangles to identify coordinate lines and squares to force matching opposite
increments. A nonlinear complete-graph covering refutes that conclusion
without its independence premise; a ternary example also refutes identifying
every physical clique with a logical line.

In the rigid case, an affine query needs exactly as many variable-cell probes
as the number of generator directions on which its coefficient is nonzero.
An adaptive decoder cannot skip one: independently changing that unread cell
would leave its execution unchanged and change the answer. The torus frame
therefore has a sharp locality/query endpoint, further generalized in
`HIGHER-FRAME-RIGIDITY.md`. Two distinct cubical faces share at most one
edge, which rules out a dependence of at most four faces over every field.
The same support argument includes the native coordinate directions.
For all d>=2,L>=3, frozen-background raw probes are exactly 2(d-1) and 2,
and correlation probes are exactly sp+sq. At the full native one-write
endpoint, raw probes are exactly 2d-1 and 3; the bilinear correlation there
does not inherit the frozen-background affine bound.
This result does not exclude multiple writes,
additional reachable information, wider cells or a different observation
contract.

## 7. A dynamic family with three distinct exact cost endpoints

`MULTIPERIOD-TRADEOFF.md` studies one raw vector with point increments and a
fixed set D of residue-sum query families. In the quotient-only contract,
all future information is already contained in those folds. Define

    R = degree of polynomial lcm {z^d-1 : d in D},
    ell = integer lcm {d : d in D},
    S = sum {d : d in D},       k = number of periods.

Then the exact information dimension is R; one-write storage is at least
ell field cells; and one-probe querying needs at least S cells and at least
k changed cells per nonzero point increment. Every endpoint has an explicit
matching constructor. The polynomial statement includes repeated roots.
The finite-field one-write and one-probe bounds permit nonlinear encodings
under their respective full-state accounting assumptions.

The first bound follows from the common kernel of polynomial reductions.
The second follows from the ell distinct projective update columns. For the
third, different nonparallel query rows cannot share one Q-valued probe cell:
their two answers range over Q^2 pairs. Each point increment changes one such
distinctly addressed query per period, forcing k changed cells.

For two distinct periods d,e with g=gcd(d,e), R=d+e-g. Retaining all d bins
and e-g selected bins of the other fold is a canonical R-cell representation
with at most two changes per point increment. An omitted bin is recovered
from d/g+e/g-1 stored values. The ell-fold representation instead changes
one cell and answers a d-bin with ell/d reads. Keeping all d+e bins uses
two changes and one read for every query.

For pairwise coprime periods, R=1+sum(d-1), ell=product(d), and S=R+k-1.
The locality cost can therefore grow multiplicatively while the future
information grows additively. The structures use bounded present state,
without any factor depending on the number of preceding updates.

These are costs of the stated aggregate quotient. If raw values or other
queries are required, their distinctions remain in a separately charged
source representation. Switching D is a schema migration, not one of the
point mutations proved cheap here.

## 8. One extra cell can remove a forced long query

`TWO-WRITE-RIGIDITY.md` proves a stronger tradeoff for two coprime periods
a,b>=3 over GF(2). Let n=a+b-1. Every n-bit **linear** sufficient encoding
whose point mutations change at most two bits must have an original fold
query equal to the parity of all n stored bits. Every exact adaptive query
algorithm needs all n probes on every input for that query.

The proof interprets every nonzero weight-at-most-two update column as an
edge of a graph on n+1 vertices. Minimum dimension fixes its kernel to the
cycle space of K_(a,b). A specialized self-contained Whitney vertex-star
argument identifies the original query stars; one is the deleted incidence
row and therefore the sum of all retained rows. Nonlinear query computation
does not change the resulting parity probe bound.

Keeping all a+b folds adds just one bit cell, still changes two cells per
point mutation, and answers every query with one probe. The cost separation
is parameterized. For periods 3 and 4, the established constructions give:

| Constructor | Stored bits | Point changes | Fold-query probes | What is proved optimal |
| --- | ---: | ---: | --- | --- |
| 12-fold frame | 12 | 1 | 4 or 3 | Storage and reachable multiplicity under one-write updates |
| Minimum linear quotient | 6 | at most 2 | Some query requires 6 | Worst-case query among every minimum linear two-write encoding |
| Both fold arrays | 7 | 2 | 1 | Space and update changes under one-probe queries |

This is an illustrative substitution, not an experiment or a claim of a
complete Pareto frontier. The theorem does not cover nonlinear minimum-space
encoders. Its a,b>=3 premise matters: a two-by-three counterexample has
minimum four-bit storage, at most two changes and at most three query probes.
All of these proof-only developments are distinct from the executed Rust
witnesses.

## 9. Evidence and scientific scope

| Source / evidence | Actual outcome |
| --- | --- |
| C15 source 544862f8652e6e9621567d6999e9c80831fbe036 / C16 evidence 98b754b71b2f4b9fa478ea56052f30a8b81b4c95 | Nine new Rust tests, three bounded exact checkers, formatting and warnings-denied Clippy passed |
| C17 source d0cb1cee6681e01f514675144830251485543613 / C18 evidence d84ecd9934f1c9e827fa2a0bc98a19f7892116d9 | Four additional Rust tests passed with the earlier nine filtered out; two new exact checkers and integration gates passed |

Full compact evidence is in `evidence/checks.json` and
`evidence/extensions.json`. Both runs used exact safe Rust 1.100.0 / Edition
2024. The cyclic and periodic modules move retained high arrays and borrow
initial low arrays; the Hodge module reads borrowed sparse background input.
All three dependency-free modules query current data lazily. u64 XOR/AND witnesses are
64 parallel GF(2) lanes, never a claim to implement GF(2^64).

The second run covered 34,880 binary periodic state/background instances,
13,692 weighted migration cases, 140 periodic migration cases, 76,504
candidate read-set decisions, 202,070 decoder checks, nine higher-frame
matrices, 156 translated correlations and 343 path/gauge cases. General
theorems rest on written proofs and independent review. The earlier Rust
tests, mathematical checkers and historical experiments were not rerun;
the changed crate received its required format/compiler/Clippy integration
gates. A binary-field test-sample degeneracy was repaired in
static review before execution and is recorded explicitly.

No hardware performance experiment, native transaction/concurrency protocol,
TTL semantics or synchronous durability is provided by these scalar witnesses.
No engine-level result follows from the finite tests. The original #19
screen, evidence, graphic-certificate source and production baseline remain
inherited; #22/#23 received no changes from this continuation.

## 10. Attribution and comparison with existing theory

The primitive algebra and graph tools have established antecedents. Repeated-
root cyclic-code ideals, finite differences, observable quotients, chain
complexes, systematic linear data structures and Hamming-graph bounds are
credited in the relevant theorem files. The investigation claims its exact
model-specific deductions and constructions, not the invention of those tools
or a certified literature-priority result.

Periodicity plus sparse differences already supports convolution algorithms:
[Clifford, Kociumaka and Porat, Section 3](https://arxiv.org/pdf/1708.05223v2)
and [Golan et al., CPM 2020, Section 3](https://drops.dagstuhl.de/storage/00lipics/lipics-vol161-cpm2020/LIPIcs.CPM.2020.15/LIPIcs.CPM.2020.15.pdf)
explicitly exploit this mechanism. Our distinctions are the exact square-zero
factor split, arbitrary two-sided point updates, immediate random coefficient
queries, charged current defects and a future update-language analysis.
Those differences do not by themselves certify a new result in the literature.

The [general online convolution lower bound](https://theoryofcomputing.org/articles/v015a002/v015a002.pdf)
concerns a fixed vector and a sliding stream, with a required output at each
arrival and worst-case hard instances. Our structure-dependent families and
different update/query language do not claim to invalidate that bound.

The graph and matroid tools also have direct antecedents:
[Azizoglu and Egecioglu, 2003](https://sites.cs.ucsb.edu/~omer/DOWNLOADABLE/SIDMA_hamming04.pdf)
for Hamming edge extremality and its attribution to Lindsey;
[Goryainov and Krotov](https://arxiv.org/pdf/2411.09698v2) for Hamming covers
and syndrome graphs; and
[Wagner, 1985](https://page.math.tu-berlin.de/~felsner/Lehre/SemMatS/Literatur/Wagner%3AWhitney%2BTutte.pdf)
for the Whitney star-recognition principle. The specific storage consequences
are proved in the accompanying reports with explicit models and counterexamples.

`NEXT.md` states the remaining mathematical and dynamic-state obligations.
Successful local constructors and a session boundary do not close Issue #24
or #19.
