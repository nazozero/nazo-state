# What the 79-row family reveals about vacancy paths and permutation orbits

Issue #26. Independent structural analysis of the accepted zero-origin,
two-vacancy-transfer family in `../orbits/rank-two-vacancy-candidate.json`.
Frozen candidate SHA-256:
`4b7207d7c386a966caf0dfdb73a411c171962d844732096d12fd6a15f2662fca`.

This note does not run another SAT search or replace the complete closure
certificate. It proves an operation-labelled geometric lemma explaining why
four-slot construction becomes substantially less constrained at budget two,
then records exact structural properties of the particular accepted decoder.
Star transpositions, permutation cycles and Boolean interpolation are
established mathematics; the application-specific deductions below make no
worldwide priority claim.

## 1. Exact vacancy paths are cycles through the deleted label

Start with a full `m`-slot arrangement of distinct labelled records. Delete
label `q` and allow at most `d` surviving records to be transferred directly
into a vacant slot, with each survivor transferred at most once. There is one
hole throughout the movement phase. A face is described by a permutation
`rho` mapping labels to positions, with `rho(q)` standing for the final hole.
The absent label is a mathematical placeholder, not a stored record.

Write the old full placement as `pi`. Define

\[
A_{q,d}=\{e\}\cup
\{\text{cycles containing }q\text{ of length }2,\ldots,d+1\},
\]

truncating the maximum length at `m`. Then the attainable faces are exactly

\[
\boxed{\rho=\pi\alpha,\qquad \alpha\in A_{q,d}.}
\]

**Proof.** The hole begins at `pi(q)`. The first transferred record occupies
that hole and leaves its old position vacant; each next transfer continues
that one hole path. No record can recur in the path because a survivor may
move only once. Therefore the changed labels and `q` form one cycle, of length
one more than the number of transferred survivors. Conversely, any such cycle
can be executed by following its hole path in the required direction, using
each participating survivor once. The unchanged labels stay fixed. There is
no exchange temporary or uncharged extra payload cell. QED.

In particular,

\[
|A_{q,d}|=\sum_{k=0}^{\min(d,m-1)}\frac{(m-1)!}{(m-1-k)!}.
\]

Composition applies the right factor first. Two full placements `pi,sigma`
can share a deletion face with at most `d` transfers from **each** endpoint
exactly when

\[
\boxed{\pi^{-1}\sigma\in A_{q,d}A_{q,d}^{-1}.}
\]

Indeed, a common face satisfies `pi alpha = sigma beta`; conversely this
equation supplies the common face when the displayed factorization holds.
The deletion and reinsertion are two separate primitive operations, each
charged its own movement budget. The formula does not turn a two-operation
home change into one primitive update.

## 2. Four slots have a universal two-transfer bridge

For `m=4,d=1`, `A` contains identity and the three transpositions through `q`.
Its product `AA^-1` contains ten relative permutations: identity, those three
transpositions and the six three-cycles through `q`. This is the inherited S4
neighbor restriction behind the original 16-full/32-face construction.

For `m=4,d=2`, `A` contains ten permutations: identity, three transpositions
and six three-cycles through `q`. In this case

\[
\boxed{A_{q,2}A_{q,2}^{-1}=S_4.}
\]

**Proof by cycle type.** The set `A` is closed under inversion, so it is enough
to factor each permutation as a product of two members of `A`. Let `q,a,b,c`
be distinct. Identity and cycles of length two or three through `q` already
belong to `A`. The remaining types have these factorizations:

| Relative permutation | Product of members of `A` |
|---|---|
| `(a b)` | `[(q a)(q b)] (q a)` |
| `(a b c)` | `(q a b) (q b c)` |
| `(q a)(b c)` | `[(q a)(q b)] [(q c)(q b)]` |
| `(q a b c)` | `(q c) (q a b)` |

Each bracket is a three-cycle through `q`. These are all the remaining cycle
types in `S4`. For a written factorization `g=u v`, use `alpha=u` and
`beta=v^-1` to obtain a common face. QED.

Thus **any two distinct full permutations** can represent the two endpoints
of one conceptual home flip without violating the bare per-edge geometric
condition at movement budget two. A home change still needs distinct visible
full permutations for exact decoding. The result does not make the entire
representation problem trivial: all chosen faces must share one decoder,
lower occupancies must close, and repeated residues must preserve opaque
payload identities. Those are precisely the obligations supplied by the
accepted 79-row family and its independent certificate.

This identifies a structural reason for the one-to-two movement change. At
one transfer, the full-state cube embedding itself has restricted edge labels;
at two, the full-state pair geometry permits every edge. The remaining
difficulty lies in making all those local choices coexist dynamically.

## 3. A parameterized barrier prevents an automatic larger-slot extension

The universal bridge is not a general theorem for all slot counts at fixed
movement budget. The following support argument states its exact limitation.

**Fixed-label support lemma.** Let `d>=1` and let
`tau=alpha beta^-1` be nonidentity, where `alpha,beta in A_(q,d)`. If `tau`
fixes `q`, then `tau` moves at most `2d-1` labels other than `q`.

**Proof.** Neither factor can be identity: otherwise the other factor would
both fix `q` and be a nonidentity cycle through `q`, which is impossible.
Because `alpha beta^-1(q)=q`, their common predecessor

\[
r=\beta^{-1}(q)=\alpha^{-1}(q)
\]

belongs to both supports and differs from `q`. Therefore the supports share
at least `{q,r}`. Each has at most `d+1` labels, so their union has at most
`2(d+1)-2=2d` labels. The product is identity outside that union and also fixes
`q`, leaving at most `2d-1` moved labels. QED.

Consequently, in `S_(2d+1)` the permutation that fixes `q` and cycles all other
`2d` labels cannot have such a common face. In particular, for five slots and
two transfers, `(1 2 3 4)` fixing `q=0` is excluded.

This is a missing **pair of endpoints**, not a nonexistence theorem for a
closed five-slot family. A representation strategy may choose different
representatives or avoid that pair. The block product of the four-slot family
also remains valid: it only requires local four-slot transitions, not universal
bridges between arbitrary global `S_(4B)` permutations.

`analyze_orbit.py` independently enumerates literal hole walks and verifies the
cycle characterization for all `q` at four slots. It supplies all 96 factorizations
for the four values of `q` and 24 relative permutations, checks their common
faces after all 24 old placements, and verifies the fixed-label counterexample
at `(d,m)=(1,3),(2,5),(3,7),(4,9)`. The general statements above rest on their
proofs, not on extrapolating those finite checks.

## 4. How the accepted family distributes its physical representations

The 79 normalized rows split as follows. `r` counts distinct visible residues;
an occupancy exceeding `r` means both homes of some residue coexist.

| Occupancy | Distinct residues | Selected rows |
|---:|---:|---:|
| 0 | 0 | 1 |
| 1 | 1 | 2 |
| 2 | 1 | 2 |
| 2 | 2 | 6 |
| 3 | 2 | 8 |
| 3 | 3 | 13 |
| 4 | 2 | 2 |
| 4 | 3 | 21 |
| 4 | 4 | 24 |

The distinct-residue full layer uses **all 24 visible permutations**, assigning
them to all 16 home words. This differs from the inherited S4/V4 relaxation's
selection of 16 distinct full permutations. Some words need one representative
and some have two; the construction does not impose a canonical layout.

For the actual accepted table, let `mu(h0,h1,h2,h3)` be the number of full
representatives of that home word. Direct exact classification gives

\[
\boxed{\mu(h)=1+
\mathbf 1[h_0h_2\lor h_1h_2\lor h_1h_3].}
\]

The three interacting pairs are the edges of the path `0--2--1--3`. A word has
one representative exactly when its home-1 support is an independent set of
that path; the other words have two. There are eight words of each kind.
This is an observed, fully checked identity for this particular certificate,
not a claim that every closed two-transfer family has this path structure.

The lower distinct-residue layers have similarly simple multiplicities:
for two records, `mu(h0,h1)=1+h1`; for three,
`mu(h0,h1,h2)=1+indicator(h1 OR h0*h2)`. This does not determine their actual
positions or prove closure by itself.

For the full layer with one doubled residue, order the two singleton home
bits by their residue ranks. The counts are:

| Doubled residue rank | Singleton `00` | `01` | `10` | `11` |
|---:|---:|---:|---:|---:|
| 0 | 1 | 2 | 1 | 2 |
| 1 | 2 | 2 | 2 | 2 |
| 2 | 1 | 2 | 2 | 2 |

When there are two doubled residues at full occupancy, both normalized exact
states represent the same logical keyset:
`[0,3,2,1]` and `[2,3,1,0]`, using `2*r+h` proof labels. Their visible arrays
are respectively `[0,1,1,0]` and `[1,1,0,0]`. The homes of equal-residue values
come from the complete arrangement, not from comparing those opaque values.

### A small homogeneous core shows where the one-move obstruction changes

The all-home-zero full word has a single placement `pi=1230` (rank to position).
Its selected all-home-zero three-record face is `p=120`. Deleting the smallest
rank from that full state leaves target positions `230`; reaching `120` uses
the two-transfer hole path `2->1, 3->2`. Deleting the largest rank instead
needs just `3->0` on the surviving highest record.

The inherited one-move rank proof forces multiple homogeneous full layouts
because extreme deletion targets are too far apart. Here the two-transfer
path supplies the missing geometric room. The full table still needs its
other mixed/repeated rows; this example is an explanatory local core, not an
independent replacement for the closure certificate.

## 5. Which simple algebraic explanations this specific table rejects

The table is not a union of fixed nontrivial group cosets on which the home
decoder is constant. The full word `0000` has the unique representative `1230`.
If right multiplication by some fixed nonidentity `g` preserved every decoded
home word, it would send that singleton representative to another representative
of `0000`, impossible. The same argument applies to left multiplication.

This rejects only a fixed constant-on-cosets explanation of **this table**.
It does not rule out different tables built from cosets, word-dependent orbit
actions, a group action that also changes the logical homes, or a more useful
parameterized construction.

One can also characterize the interaction order of its full-layer decoder in
a precise comparison basis. For a rank-to-position permutation `p`, define
the six Boolean variables

\[
b_{ij}=[p_i<p_j],\quad 0\le i<j<4.
\]

Over `GF(2)`, **each of the four decoded home functions for this full layer has
polynomial degree exactly three in these six variables**. A constant, affine,
or quadratic polynomial cannot reproduce any of the four functions on all
24 permutations. Cubic polynomials reproduce all four exactly.

The upper bound has a simple general explanation. The indicator of one exact
order `a0,a1,a2,a3` is the product of its three adjacent-order comparisons.
Only that total order satisfies the chain. Express a reversed comparison as
`1+b_ij`; summing the relevant indicators over `GF(2)` represents any function
on `S4` with degree at most three. This is ordinary Boolean interpolation,
not a new storage theorem.

For the exact lower bound, the checker supplies, for each home coordinate,
eight permutations on which every degree-at-most-two monomial has even sum
but the required home bit has odd sum. For home rank 0, one such witness is

`0321, 1032, 1302, 1320, 2013, 2031, 2301, 3012`.

Any quadratic combination would also sum to zero on those same inputs,
contradicting the output parity. The other three witnesses and explicit cubic
coefficient lists are retained in `orbit-structure-results.json`. The dimensions
of the evaluated degree-0/1/2/3 spaces are `1,7,18,24`, checked by binary linear
algebra and by direct parity/cubic evaluation.

These facts do not lower-bound arbitrary decoder instructions, query probes,
other feature bases, or a different valid family. The cubic formulas are not
being substituted for the full membership/closure table, and their existence
alone does not make the algorithm faster. They do show that the current
certificate contains essential three-way interactions in this natural order
basis, so a purely pairwise or affine explanation would lose information.

## 6. What to generalize next

The useful next target is a family of operation-labelled cycles and compatible
decoders whose lower layers close under arbitrary requests, not merely a larger
static permutation code. The four-slot universal bridge supplies a proven
base case; the fixed-label support barrier identifies which naive extension
fails first. The path-like multiplicity pattern is a possible construction
hint, but has not yet been turned into a recursive closure theorem.

For the present project, the exact worst-case threshold `d*=2` is justified
only for the four-slot uniformly rank-equivariant model (universe containing
at least four residues), using the inherited `d<=1` impossibility and the new
complete positive family. The block product proves an upper bound of two
local transfers for arbitrarily many fixed blocks; it does **not** prove a
global two-move lower bound for unrestricted larger representations.

Reproduce this structural analysis with:

```sh
python3 research/exact-orbits/s4/analyze_orbit.py
```

Its retained receipt is `orbit-structure-results.json`. It reads the fixed
79-row candidate, invokes no solver, and writes only this subtask's files.
