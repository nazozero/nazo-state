# Bounded primary-source audit of the gain constructions

Date: 2026-11-29, Asia/Shanghai. Issue #27. This audit used eight targeted
queries and read the relevant sections of five additional primary papers.
It did not repeat finite checks or store downloaded papers in the repository.
It supplements the existing Hall/batch-code, Zaslavsky, Funk–Pivotto–Slilaty
and Han–Li–Chen source work; those papers are not counted as new coverage.

## 1. Verdict, separated by mathematical ingredient

| Claim or ingredient | Finding in the inspected literature |
|---|---|
| Two nonzeros per column; graph edges represent raw coordinates | Established nonbinary cycle-code representation |
| A cycle is independent when the alternating product of coefficients differs | Exact pre-existing full-rank criterion, explicitly published by 2007 |
| Convert gains to powers and exclude zero signed exponent sums | Exact pre-existing technique, not a new proof method here |
| Product exponents `p_{j,l}=j*l` | Exact pre-existing structured ingredient in Fossorier 2004, §III.B.2 |
| Sparse update cost and recovery by small dual supports | Established update-efficiency/local-repairability framework |
| Uniform two-gain complete-pair construction with S={2,8} | No exact complete-pair instantiation located in this bounded audit; ingredients are classical |
| Exact smallest-component read optimum via the zero-edge Mantel count, including H4 exception | No exact corresponding closed-form retrieval theorem located in the inspected sections |
| Ordered complete-pair exponent `v(u+v)` and claimed bounded-availability code | No exact formula match located; it can be simplified to the classical product ingredient `uv` as derived below |
| Exact query optimum from a C3/C4-free zero-edge graph | No exact retrieval-cost match located in this bounded audit; short-cycle extremal counting itself is classical |

“Not located” records only the scope of this search. It is not evidence of
worldwide priority, independent invention in the literature, patent novelty,
or superiority over every established erasure-code family.

## 2. Primary sources actually inspected

### P1. Peng and Chen, 2007: nonbinary cycle cancellation

Rong-Hui Peng and Rong-Rong Chen, *Design of Nonbinary Quasi-Cyclic LDPC Cycle
Codes*, ITW 2007. [Author-hosted paper](https://my.ece.utah.edu/~rchen/pub/itw07.pdf).
Read §III around Lemma 3.1, equations (4)–(6), Theorem 3.2, and the subsequent
construction steps.

The paper explicitly connects a rank-deficient normal-graph cycle to a
low-weight codeword. Its full-rank condition compares alternating products
of nonzero coefficients. Expressing coefficients as powers turns the same
condition into a nonzero alternating exponent sum modulo q−1. It then
chooses QC shift and field coefficients against cycle constraints.

**Overlap:** exact underlying cycle-independence and exponent-sum methods.
**Difference:** the inspected construction searches QC/cage-based constraints;
it does not give the repository's complete-pair two-gain family or the charged
hint-plus-allowed-raw minimum-probe theorem. Calling cycle cancellation or
the gain-product criterion newly invented would be incorrect.

### P2. Fossorier, 2004: explicit product exponent arrays

Marc P. C. Fossorier, *Quasi-Cyclic Low-Density Parity-Check Codes From
Circulant Permutation Matrices*, IEEE Transactions on Information Theory
50(8), 1788–1793 (2004), DOI
[10.1109/TIT.2004.831841](https://doi.org/10.1109/TIT.2004.831841).
[Full paper](https://www.josephboutros.org/ldpc_vs_turbo/ldpc_Fossorier_ITaug04.pdf).
Read Theorem 2.1 and **§III.B.2**, printed page 1790.

The structured product construction is explicitly `p_{j,l}=jl mod p`.
Its four-cycle condition factors into a product of differences. The paper
identifies this construction with array codes and also explains that its
unrestricted product-array Tanner graph has unavoidable six-cycles.

**Overlap:** exact product-exponent ingredient and factorization technique.
**Difference:** a QC array with independent row/column index sets is not the
same graph as one column per unordered hint pair, oriented by vertex order.
Its Tanner-girth limitation cannot be imported as a contradiction to our
different no-balanced-normal-triangle/four-cycle claim. Conversely, the
ordered code cannot claim to have originated product exponents.

### P3. Chao Chen, 2014: unavoidable interconnected-cycle supports

Chao Chen, *An Ontology-Based Approach to the Optimization of Non-Binary
(2,v)-Regular LDPC Codes*, [arXiv:1409.2019](https://arxiv.org/abs/1409.2019),
[paper](https://arxiv.org/pdf/1409.2019). Read the opening two pages and the
reference entries identifying its earlier cycle-cancellation work. The large
enumerated tables were not read in full.

This report distinguishes individual cycle submatrices, whose rank can be
improved through coefficient selection, from interconnected-cycle supports
with more columns than rows, which necessarily retain a dependency. It uses
that distinction to organize low-weight codeword patterns.

**Overlap:** the support/rank obstruction behind the repository's four- and
five-coordinate counterexamples is established coding structure. Coefficient
selection does not remove an information deficit in an overfull support.
**Difference:** the report studies symbol/bit-distance patterns and randomized
cycle cancellation, not the exact charged raw-plus-hint query objective or
the minimum-successful-component result.

### P4. Mazumdar, Chandar and Wornell, 2014: update and recovery support

Arya Mazumdar, Venkat Chandar and Gregory W. Wornell, *Update-Efficiency and
Local Repairability Limits for Capacity Approaching Codes*, IEEE JSAC 32(5)
(2014). [Author-hosted paper](https://mazumdar.ucsd.edu/papers/JSAC-final.pdf).
Read §II Definitions 1–2, Propositions 1–2, the dual-code discussion, footnote
4, and the opening of §III.

The paper relates a linear encoder's update cost to generator-row weight,
and local recovery to low-weight dual-code supports. It distinguishes
nonadaptive exact recovery from adaptive/probabilistic variants and discusses
the conflict between small update support and broad adversarial correction.

**Overlap:** sparse updates, local repair supports, and adaptive variants are
established concepts. Our transposed G convention does not make them new.
**Difference:** its channel-capacity/asymptotic models differ from the specified
raw-only forbidden coordinates with all hints available. No inspected passage
states the complete-pair Mantel formula or its H4 exception.

### P5. Xu et al., 2021: finite-field/QC constructions with searched masks

Hengzhou Xu et al., *Design of Nonbinary LDPC Cycle Codes with Large Girth
from Circulants and Finite Fields*, Wireless Communications and Mobile
Computing (2021), [DOI 10.1155/2021/4099918](https://doi.org/10.1155/2021/4099918).
Read the abstract, §4.1 around Theorem 1, and §4.2.1.

This construction combines circulant/masking choices with finite-field
exponent matrices; the abstract separately describes choosing nonzero field
entries randomly. Theorem 1 reduces isomorphic location-set searches, while
§4.2.1 gives field-to-circulant expansion and row constraints.

**Overlap:** reducing coefficient/layout discovery by explicit algebra and
structured matrices is established practice. **Difference:** the inspected
construction has circulant lifting and searched masks rather than the implicit
one-coordinate-per-pair indexing and exact retrieval cost used here. No exact
two-gain complete-pair or ordered polynomial formula was identified there.

## 3. A simplification discovered during this audit

The draft four-unavailable construction used

`w(u,v)=v(u+v)` for `1<=u<v<=H`.

Its extra square term is not necessary for excluding balanced triangles and
four-cycles. Set instead

`w(u,v)=uv`, with signed gains `alpha^w` in the same ordered graph model.

For `a<b<c`, the triangle exponent is

`ab+bc-ac = ab+c(b-a) > 0`.

For `a<b<c<d`, representatives of the three unoriented four-cycles give:

| Cycle | Signed exponent |
|---|---|
| a-b-c-d-a | `ab+bc+cd-ad = b(a+c)+d(c-a) > 0` |
| a-b-d-c-a | `ab+bd-cd-ac = (b-c)(a+d) < 0` |
| a-c-b-d-a | `ac-bc+bd-ad = (b-a)(d-c) > 0` |

All absolute values are strictly below `3H^2`. An element of multiplicative
order greater than `3H^2` therefore prevents every listed exponent from
vanishing modulo that order. The older `6H^2` condition remains sufficient.
Leaf elimination then gives the same at-most-four-column independence in
the simple complete-pair support graph. No new finite test was run as part
of this prior-art audit; the derivation was sent to root and the algebra
researcher for independent review before implementation.

This simplification makes the relationship to P2 more direct. The product
exponent ingredient must receive classical attribution. The ordered support,
all-three-cycle-type proof, explicit field-order budget, and retrieval-cost
interpretation remain separately stated mathematical work. P2's QC Tanner
graph theorem is not an exact theorem match for this graph representation.

## 4. Do not conflate syndrome distance and complete storage distance

The repository stores independent raw x and hints y=Gx. All hints are assumed
readable. Every r columns of G being independent is equivalent to minimum
distance at least r+1 for the kernel code `ker(G)`. That is the direct
connection to the cycle-code papers.

It is **not** a distance-r+1 statement about the full stored vector `(x,Gx)`.
A single nonzero raw-coordinate delta changes that raw and two hints, so the
full systematic encoding has distance at most three. Therefore arbitrary
three/four erased cells that may include hints are not promised by these
raw-unavailability constructions. This explains why the paper models and
our exact storage/query model need separate comparisons.

Likewise, Tanner girth, normal-graph cycle length, balanced-cycle rank,
minimum codeword weight, the number of recovery probes, and CPU cost are
different quantities. A favorable bound on one must not be relabeled as a
bound on another.

## 5. Search log and access limits

Exactly eight targeted search queries were issued; subsequent calls only
opened or located sections within returned primary sources.

| # | Engine | Query |
|---:|---|---|
| 1 | system2 | `nonbinary cycle codes column weight two minimum distance 5 coefficients complete graph` |
| 2 | system2 | `antivoltage complete graph polynomial labeling no balanced cycles length four` |
| 3 | system2 | `update efficient codes sparse parity check matrix graph exact repair read complexity` |
| 4 | system1 | `"gain graph" "product-free"` |
| 5 | system1 | `"nonbinary" "cycle codes" "full rank" coefficients` |
| 6 | system1 | `"voltage" "polynomial" "complete graph" girth` |
| 7 | system1 | `"sparse" "retrieval" "Mantel" code` |
| 8 | system1 | `LDPC codes explicit product exponent matrix i j array codes Fossorier` |

Query 7 mostly returned irrelevant semantic-retrieval material and provides
weak negative coverage. Exact phrase absence in query 4 is also weak evidence.
Huang–Zhou–Willett's 2010 *Structure, Property, and Design of Nonbinary Regular
Cycle Codes* was discovered, but its CiteSeer-hosted full PDF returned 403.
Its search excerpt was not treated as a fully inspected source. No coverage
claim is made for all conference proceedings, all matroid extremal literature,
all product-free-set constructions, or all batch/recoverability code families.

## 6. Appropriate contribution wording

Use “explicit, proved constructions and exact retrieval-cost specializations
within the present research program,” together with the prior-art boundaries
above. The strongest candidate contribution is the specified combination of
fixed metadata-free coefficients, sharp fixed-footprint capacity, exact
charged local decoding and its exceptional case, plus the separate ordered
construction and reuse/dynamic accounting. This audit does not certify that
the combination, its individual formulas, or the simplified product labeling
have never appeared elsewhere.

The next literature gate would compare these exact statements with coding-
theory and frame-matroid specialists, using the full hypotheses and cost model.
That gate is distinct from the mathematical correctness and finite evidence
already retained. It must not be silently marked complete by this bounded
search.
