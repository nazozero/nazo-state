# Several periodic queries: exact information, write and read endpoints

Date: 2026-11-29, Asia/Shanghai. Issue #24 / #19 continuation after the C17
executable source freeze. This document is proof-only: it changes no Rust
module or checker and reports no new execution. It combines independently
developed observations from the bounds, future-observability and coordinating
research roles. Independent review is requested before its checkpoint is
treated as reviewed evidence.

**Result.** For a fixed family of residue-sum queries, the minimum information
dimension, minimum one-write state and minimum one-read state are different
quantities. Write `D` for the set of requested periods, and define

\[
\ell=\mathop{\rm lcm}_{d\in D}^{\rm integers} d,
\qquad H(z)=\mathop{\rm lcm}_{d\in D}^{F[z]}(z^d-1),
\qquad R=\deg H,
\qquad S=\sum_{d\in D}d,
\qquad k=|D|.
\tag{1}
\]

The exact information dimension is `R`. One changed field cell per point
mutation requires at least `ell` field cells, and an `ell`-fold representation
attains it. One field-cell probe for every query requires at least `S` field
cells and at least `k` changed cells per nonzero point mutation; storing all
the requested folds attains both. The lower bounds for arbitrary nonlinear
encodings use a fixed finite-field alphabet and the precise model below.

For two periods `d,e`, `R=d+e-gcd(d,e)`. There is also an explicit canonical
`R`-cell representation with at most two changes per point mutation. Its
omitted-bin queries have a fully charged reconstruction cost. These are
constructive cost endpoints for one unbounded parameter family, not an
assertion that one representation minimizes all three costs simultaneously.

## 1. Observation and update contract

Let `q>=1` and let `D` be a nonempty **set** of positive divisors of `q`.
The fixed public parameters are `q,D` and the field `F`. A source vector
`a=(a_0,...,a_(q-1))` defines, for every `d in D`, the fold

\[
F_d(a)_r=\sum_{0\le j<q:\,j\equiv r\pmod d}a_j,
\qquad 0\le r<d.
\tag{2}
\]

A query supplies `(d,r)` and asks for that field value. A mutation supplies
`(j,delta)` and means `a_j <- a_j+delta`. All source vectors and all such
finite update sequences are legal. The mutation descriptor is explicit;
recognizing it in a long unstructured input is not free.

The logical state for the **quotient-only model** is the complete collection
`(F_d(a))_(d in D)`. Two sources producing the same folds are equivalent.
This is a closed update model: a point mutation adds `delta` to exactly one
bin of each fold, independently of any omitted source information. The
same queries after any common future sequence continue to agree. Thus the
present quotient is also the complete future quotient for this declared
interface.

If the application also requires raw point queries, this quotient is not
the full logical state. Distinct vectors in its kernel are then observable.
In the cyclic-product applications the raw high arrays remain stored and
these folds are auxiliary data; their space must be added to the retained
sources. None of the source-free lower bounds below secretly includes free
access to those arrays.

### 1.1 Cell and probe models

The strongest lower bounds assume `F=F_Q`, a finite field. Persistent memory
has a fixed number of `Q`-valued cells; all mutable tags, addresses, cached
answers, decoder choices and other value-dependent information count. There
is no free source copy, update transcript or mutable public selector. The
decoder and fixed public parameters are fixed throughout the operation
sequence. Reads and computation during an update may be arbitrary.

A one-write update changes at most one persistent cell. A one-probe query
may inspect at most one persistent cell. Before that probe its address
depends only on the supplied query and the fixed public parameters, since
there has been no observation of current memory. There is no uncounted
value-dependent routing information. We count the final changed cells as
well as the cells read, separately from field arithmetic, index arithmetic,
input parsing and output publication.

Linear dimension statements and positive constructions work over every
field. For infinite fields, arbitrary nonregular encoders can defeat a
cardinality argument; no nonlinear finite-symbol lower bound is inferred
from dimension alone. Likewise, a machine word containing several field
symbols has a different alphabet and is not one cell in this model.

## 2. The exact common-information quotient

Represent the source by `a(z)=sum_j a_j z^j`, of degree less than `q`.
Reduction modulo `z^d-1` is precisely the fold in (2). Since every `d`
divides `q`, each `z^d-1` divides `z^q-1`, and so does their monic polynomial
least common multiple `H` from (1).

**Theorem 1.** The combined fold map has rank exactly `R=deg H`. Its kernel
is the space of degree-`<q` polynomials divisible by `H`. The remainder

\[
a(z)\bmod H(z)
\tag{3}
\]

is an exact `R`-coordinate sufficient representation. Over `F_Q` the logical
quotient has exactly `Q^R` states, so `R` field cells are information-minimal
even for arbitrary deterministic encodings under the counted-state model.

**Proof.** All folds vanish exactly when every `z^d-1` divides `a`, which
is equivalent to `H` dividing `a`. Within polynomials of degree less than
`q`, the multiples of this monic degree-`R` polynomial have dimension
`q-R`. Thus the rank is `R`. A remainder of degree less than `R` determines
every fold because each `z^d-1` divides `H`; conversely identical folds
mean the difference is divisible by `H`, so its remainder is zero. Every
degree-`<R` polynomial occurs as a source, giving surjectivity onto `F^R`.
The finite-field count and capacity lower bound follow. QED.

No square-free assumption is used. Repeated factors when the characteristic
divides one of the periods are handled by polynomial divisibility with
their actual multiplicities.

Theorem 1 gives a minimum information representation, not sparse updates:
a point mutation changes (3) by `delta*(z^j mod H)`, whose coefficient
vector can be dense. Similarly, decoding a requested fold may require
several retained coordinates. Precomputing those vectors or changing a
basis does not remove their charged storage and access costs.

For two periods, the polynomial gcd identity valid over every field is

\[
\gcd(z^d-1,z^e-1)=z^g-1,\qquad g=\gcd(d,e).
\]

Consequently

\[
R=d+e-g.
\tag{4}
\]

Equivalently, the two partition rowspaces intersect in the `g`-dimensional
space of functions constant on the components of the residue-overlap graph,
as proved in `PERIODIC-TRANSITIONS.md`. This also explains the exact shared
information without assuming a Fourier basis or dividing by bin sizes.

## 3. The exact one-write endpoint

The logical increment caused by the source coordinate `j` is the column

\[
w_j=(e_{j\bmod d})_{d\in D}
\tag{5}
\]

in the combined fold space. Two such columns are equal exactly when their
indices agree modulo every `d`, hence modulo the integer lcm `ell`. Moreover,
they cannot be different nonzero scalar multiples: in each block their
unique nonzero entry is one, so proportionality forces the same positions
and scalar one. There are exactly `ell` distinct projective directions,
since `ell` divides `q` and all residue classes occur.

**Theorem 2.** In the finite-field model, every exact representation supporting
all point mutations with one changed cell needs at least `ell` cells. Its
reachable set contains at least `Q^ell` physical representations, regardless
of how many extra slots are allocated. Both bounds are attained.

**Proof.** From a fixed physical state, the allowed updates have
`ell*(Q-1)` distinct nonzero logical successors. With `m` field cells there
are at most `m*(Q-1)` one-cell physical successors, so `m>=ell`.
For the stronger reachable-set statement, apply the induced-degree bound
proved in `ONE-WRITE-EQUALITY.md`: a nonempty closed reachable set `A`
inside a `Q`-ary Hamming graph has average internal degree at most
`(Q-1)log_Q|A|`. Its required degree is at least `ell*(Q-1)`, giving
`|A|>=Q^ell`.

For attainment, retain the `ell`-fold

\[
Z_t=\sum_{j\equiv t\pmod\ell}a_j,\qquad 0\le t<\ell.
\tag{6}
\]

An input `(j,delta)` changes only `Z_(j mod ell)`. Each requested answer is

\[
F_d(a)_r=\sum_{0\le t<\ell/d}Z_{r+td}.
\tag{7}
\]

All `Q^ell` fold vectors are reachable by independently changing source
coordinates `0,...,ell-1`, so this construction attains both bounds. QED.

A `d`-period bin query uses exactly `ell/d` stored-value reads in this
constructor. Initialization can read the source once and add every source
value to its one destination fold; it costs `q` raw reads plus `O(q+ell)`
field/index work and initialization. Query accumulation and index arithmetic
remain charged. There is no update-history list.

The map from the `ell` retained folds to the logical quotient has rank `R`.
Each logical state in this construction therefore has exactly
`Q^(ell-R)` representations. The same number is a lower bound on average
for any one-write representation. When `ell>R`, no canonical one-write
representation exists even with extra cells. This does not mean the extra
states contain observable information or an ever-growing history. They are
bounded representation alternatives required by this locality contract.

## 4. The exact one-query-probe endpoint

**Theorem 3.** Under the fixed-public-parameter one-probe model, answering
every requested bin with one field-cell probe requires at least

\[
S=\sum_{d\in D}d
\tag{8}
\]

cells. Every nonzero source point mutation must then change at least `k`
cells, even if additional memory is available. Storing every fold array
attains `S` cells, `k` changed cells per nonzero point mutation and one probe
per query.

**Proof of space.** All the `S` query rows in (2) are pairwise nonparallel.
Different bins in one partition have disjoint nonempty supports. Bins for
different periods have support sizes `q/d` and `q/e`, which are different,
so their indicator rows cannot be nonzero scalar multiples. Any two such
linear observations therefore have a joint range of `Q^2` value pairs.

For a one-probe query, the first address is determined before reading
memory. If two queries use the same cell, their two outputs are functions
of that one `Q`-valued cell and the fixed public query parameters. They can
then realize at most `Q` different pairs, contradicting `Q^2`. Each query
is nonconstant, so it cannot always return without probing. Thus all `S`
queries require different fixed probe addresses and `m>=S`.

**Proof of updates.** A nonzero point increment changes exactly one answer
in each of the `k` period partitions. Those `k` queries use distinct cells
by the preceding argument. Keeping any such cell unchanged would keep
that query's output unchanged, so all `k` cells must change. The proof does
not assume linear memory contents, a unique physical representation or an
information-minimal allocation.

**Attainment.** Store the arrays `F_d(a)` themselves. Update one bin in each
array, and read the requested bin directly. This is a canonical encoding
of the logical state, with exactly `S-R` independent linear constraints
between stored entries but no multiple representations of one logical
state. QED.

The update lower bound is tied to fixed one-probe decoding. A free mutable
address selector or a free copy of the latest update would violate the
model and can invalidate the argument. Queries taking several probes may
use earlier read values to choose later addresses and are not covered by
this theorem. The one-write theorem, in contrast, already permits adaptive
update addresses and unlimited update reads.

The direct constructor can build all folds in one source pass, using `q`
raw reads and `O(kq+S)` additions/index work. Reading each source value once
does not make its `k` accumulator updates free.

## 5. Two periods: a minimum-information, two-write construction

Now let `D={d,e}` with `d!=e`, write `g=gcd(d,e)` and denote the two folds
by `A_i` and `B_j`. Their common-information constraints are

\[
\sum_{i\equiv c\pmod g}A_i
=\sum_{j\equiv c\pmod g}B_j,
\qquad 0\le c<g.
\tag{9}
\]

These are `g` independent constraints. The combined rank is `d+e-g`.
Keep all `d` entries of `A`, and only the entries `B_j` with `g<=j<e`.
There are exactly `R=d+e-g` retained values.

**Theorem 4.** This is an information-minimal canonical representation over
`F_Q` and a dimension-minimal linear representation over every field. Each
source point update changes at most two stored values. Every `A` query
uses one read; every retained `B` query uses one read; an omitted `B_c`
uses

\[
\frac d g+\frac e g-1
\tag{10}
\]

reads in the displayed reconstruction.

**Proof.** For each omitted index `0<=c<g`, recover

\[
B_c=
\sum_{i\equiv c\pmod g}A_i
-\sum_{\substack{j\equiv c\pmod g\\j\ge g}}B_j.
\tag{11}
\]

Thus the retained values determine the whole quotient. Conversely they
are a set of exactly `R` linear functions spanning a rank-`R` space, so
they are independent and every vector in `F^R` is attained. They define
one physical state for each logical state.

For input `(j,delta)`, increment `A_(j mod d)` and, only if `j mod e>=g`,
increment `B_(j mod e)`. Equation (9) then reconstructs exactly the correct
change of any omitted bin. This touches at most two retained cells and is
closed under arbitrary histories. Formula (11) reads `d/g` old bins and
`e/g-1` retained new bins, proving (10). QED.

The dimensions separating the two-write and one-write endpoints satisfy

\[
\ell-R=\frac{(d-g)(e-g)}g.
\tag{12}
\]

Hence when neither period divides the other, `ell>R`. In the finite-field
model, a canonical one-write implementation is impossible, while Theorem 4
gives a canonical two-write implementation. The minimum worst-case write
count among canonical implementations is therefore exactly two, even if
more cells are offered. With nested periods, `ell=R` and retaining the finer
fold instead gives a canonical one-write representation.

The three explicit two-period endpoints are:

| Representation | Stored field values | Changed values per point mutation | A-bin reads | B-bin reads |
| --- | ---: | ---: | ---: | ---: |
| `ell`-fold frame | `ell` | at most `1` | `ell/d` | `ell/e` |
| canonical quotient basis | `d+e-g` | at most `2` | `1` | `1`, except the `g` omitted bins costing `d/g+e/g-1` |
| both complete fold arrays | `d+e` | `2` for a nonzero delta | `1` | `1` |

The table gives proved endpoint bounds, not a complete Pareto frontier.
It does not assert that every two-write, minimum-space encoding must have
the same expensive queries. The companion `TWO-WRITE-RIGIDITY.md` proves a
sharper conditional result: over GF(2), for coprime `d,e>=3`, every
minimum-dimensional **linear** encoding with at most two changed cells
per point mutation has some original bin requiring all `R=d+e-1` probes,
even with an adaptive nonlinear query decoder. The omitted bin in (11)
attains that worst-case bound. The companion also explains why a period
two and unrestricted nonlinear encodings need separate treatment.

## 6. Gaps that grow with the parameters

If the distinct periods are pairwise coprime as integers, then

\[
\ell=\prod_{d\in D}d,
\qquad R=1+\sum_{d\in D}(d-1),
\qquad S=\sum_{d\in D}d=R+k-1.
\tag{13}
\]

For the rank formula, each pair of `z^d-1` polynomials has gcd `z-1`.
After accounting for that common factor, no other factor is shared. In
positive characteristic at most one of the pairwise coprime periods is
divisible by that characteristic; any repeated `z-1` factor remains with
its full multiplicity in that one polynomial. Thus the degree of the lcm
is still the sum of degrees minus `k-1`. The formula includes the case in
which the period one is present.

Already with two coprime periods `d,e`, the information dimension is
`d+e-1`, one-write memory is `de`, and one-read memory is `d+e` with two
changed cells per point mutation. The one-write query fanouts are `e`
and `d`. Letting coprime periods grow makes the one-write space gap
unbounded relative to information dimension. These are parameterized
proofs, not observations from a fixed small instance.

For illustration only, periods `3,4` give `R=6`, `ell=12`, `S=7`.
The canonical six-cell basis has at most two writes and one omitted bin
requiring six reads in its stated decoder. The twelve-cell fold frame
has one write and reads four or three values per query. The seven-cell
cache has two writes and one read for every query. These numbers are
direct substitutions into the theorems, not an executed experiment.

## 7. Connection to dynamic periodic coefficients and migration

In `ACTIVE-COEFFICIENTS.md`, a fixed period's future coefficient family can
require both high folds instead of their one current mixture. If a declared
coefficient/query family can isolate each of several periodic contributions,
the relevant high information is the bundle in Theorem 1: its minimum
dimension for one independent high source is `R`, and for two independently
observable high sources it is `2R`. The integer-lcm frame gives the charged
local-update alternative. The conclusions concern that aggregate subsystem;
they do not constitute a new full convolution implementation for arbitrary
multiple backgrounds.

This is also different from a one-time period migration. In
`PERIODIC-TRANSITIONS.md`, old `d`-folds are given and the task is to obtain
new `e`-folds by reading retained raw coordinates. Its new-information
deficit is `e-g`, while its exact optimal raw supplementation depends on
the coordinate-access contract. Here both query families must remain
available online, so their common logical state has dimension `d+e-g`.
No raw migration cost is paid implicitly at every query or update.

Changing the period family enlarges or changes `H`, `ell` and the requested
queries. It is an explicit schema migration, not one of the constant-cost
point mutations proved here. Changing an actual background while preserving
all raw values may also change many defect entries. The aggregate formulas
do not remove those separate reconstruction and publication obligations.

## 8. What this resolves and what remains open

This family separates three costs with exact reasons:

* `R` describes information that the future query contract distinguishes.
* `ell` describes the one-write locality requirement and its necessary
  bounded representation multiplicity.
* `S` together with `k` describes the one-probe query requirement and the
  writes required to keep those independently addressed answers current.

The constructions carry no event history. Some retained state is derived
cached information; another construction retains unobservable gauge choices
forced by its one-write constraint. Neither kind should be confused with
the `R` independent quantities that queries actually distinguish, nor with
the number of earlier updates.

Classical polynomial remainders, partitions, Hamming neighborhood counts
and isoperimetry are the tools, with attribution in the linked companion
documents. This document's contribution within the investigation is their
joint exact application to one dynamic observation family, including
matching constructions and charged alternatives. No global literature
priority or hardware advantage is claimed.

The next constructive question is the tradeoff between these endpoints:
whether small numbers of probes and writes can coexist near `R` cells for
general period families, with nonlinear encodings, adaptive multi-probe
queries or carefully bounded extra state. A further question is how to
change the family without paying for summaries that will never be queried.
The endpoint theorems constrain those searches; they do not close them.

