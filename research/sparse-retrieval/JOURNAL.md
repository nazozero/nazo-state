# Research journal

## C0 — 2026-11-29

Remote issue and immutable parent verified. New independent branch created.
Inherited positive and negative controls reproduced independently (660 cases).
Three hypotheses frozen: exact redundant-row locality, gain-field extension,
and vector-potential shared-support decoding. No new family accepted yet.
No original researchers' files, branches or Issues changed.

## C1 — accepted first constructions and independent checks

Graph G1/G2 gives exact component-based query costs and the extra-row gap;
G3 links this gap to sparse linear compression rigidity on 3-connected graphs.
17,075 complete graph queries agree with the inherited Rust evaluator;
20,328 tiny invertible basis transforms check the rigidity corollary.

The first gain-code construction attains the sharp H(H-1) capacity for at
most three unavailable coordinates. Its 140,300 query certificates and
47,913 small column-rank checks pass. The greedy generator uses GF(256),
H<=65, explicit coefficients and local (not always optimal) plans. All 96
H=3 exact comparisons retain the 12 plans that read two cells above optimum.

Batch vector potentials, target-forest feasibility and two-target multiway-cut
hardness are independently reviewed. Controls include 1,252 small batches,
11 cycles, 51 omitted-row variants, 729 weighted terminal instances and 64
all-unit parallel-raw reductions. A four-raw counterexample proves that even
the best union of individually optimal scalar plans can lose to a joint plan.

Next: test the root's uniform product-free gain set {2,8} over fixed GF(256),
which would remove all coefficient tables and H-dependent alphabet bounds;
derive exact local optimality or keep a counterexample. Separately investigate
two-row Whitney re-encoding at a fixed separator, charging discovery and
topology metadata. These are new hypotheses, not C1 acceptance claims.

## C2 — uniform algebra and dynamic graph representation

Accepted uniform two-gain construction for arbitrary H on one fixed alphabet,
implicit metadata and stable IDs; exact smallest-component query optimum for
H=3 or H>=5; independently solved H=4 exception. The fixed-footprint nonlinear
capacity extension is proved via a restricted Hall condition. Found and
credited the exact classical Hall inequality rather than claiming it as new.

The current uniform family has 140,300 complete certificates / 47,913 rank
checks; a separate polynomial/Gaussian checker covers GF(5), GF(8), GF(256),
5,067 rank subsets, 672 certificate/value cases and 384 update/query steps.
The old greedy batch is not added to these counts. Small alphabet controls
and all 269 normalized H4 solutions across three fields are retained.

Whitney recoding now has a parameterized two-row equation and an explicit
all-target worst-read improvement family (p=2,r=1: six to four data probes).
1,040 exact availability cases agree with frozen Rust cuts. Its independent
basis checks and sequential Rust histories are identified separately. Root
review corrected the terminal read-modify-write accounting before acceptance.
The 4,720-case same-L bipartite control makes the space/read tradeoff visible.

Next hypothesis: the four-unavailable capacity frontier and an explicit
ordered-pair exponent v(u+v), with a declared field-order bound, may attain
the new frontier without searching edge coefficients. Test triangle/four-cycle
factorizations and independent ranks before claiming it. No large search is
needed; preserve any small-dimension exception in the subsequent read theorem.

## C3 — four-unavailable frontier and a simpler explicit formula

The fixed-footprint nonlinear capacity is now bounded by
L<=binom(H,2)-s(H-3)/2, using the classical restricted Hall count. At equality
and H>=5, every hint pair occurs exactly once. A field-linear full-capacity
encoding needs at least H field elements; unlike the three-unavailable
family, no fixed field serves unbounded H.

The initial exponent v(u+v) was correct. A bounded primary-source audit
identified the classical product-exponent ingredient and prompted the simpler
w(u,v)=uv. An element of order M>3H^2 gives four-column independence without
an edge-coefficient search or table. Root and two researchers independently
checked all triangle/four-cycle identities and the twelve H=5 five-cycles.
The old square term and the stronger M>6H^2 condition were unnecessary.

The minimum successful forbidden-tree component has m<=4 vertices and exact
cost mH-m(m+1)/2. A C3/C4-free zero-coefficient graph bounds every competing
support. The remaining H=5 case is closed by twelve explicit nonzero cycle
exponents. The theorem covers all H>=3, including exact deterministic
adaptive decoders in the fixed independent-symbol model.

Rust F257/alpha=3 on H=3..6 passed 8,518 complete query certificates, 2,388
column-rank checks, all 168 small cell-subset optima and 4,096 sequential
delta steps. A separate graph checker independently repeated the 2,388
rank configurations and checked 4,960 triangle / 107,880 four-cycle identities,
34 path-gain cases and 32,893 integer cost bounds. Repeated coverage is not
added together. The CLI field-budget gate was made overflow-safe before
binding the accepted source and receipt.

The audit credits restricted Hall counting, gain-cycle rank tests, product
exponents, sparse update/local repair concepts and classical extremal bounds.
It found no exact retrieval-cost theorem match in the inspected sources, which
does not establish worldwide priority. All hints must remain available:
the kernel-code distance is not the distance of the systematic stored vector.

Next: consolidate the accepted claims, runbook, source bindings and precise
recovery tasks. The next mathematical frontier is the gap between the linear
alphabet lower bound Omega(H) and the explicit O(H^2) construction; no large
search is authorized by a speculative extrapolation of these receipts.

## C4 — consolidated review and portable handoff

Added REPORT.zh_CN.md, an updated navigation index, a portable archive-first
VERIFY.md and a complete source/receipt manifest. A separate read-only review
matched the final four-unavailable theorem, Rust code and accepted receipt,
including the supported H=3..9 versus tested H=3..6 distinction, temporary
support allocation/sorting, raw-only unavailability and restricted F257 values.
Documentation does not relabel borrowed slice reads as an allocation-free
streaming implementation or algebraic growth as physical zero-copy resize.

No additional broad finite batch or hardware benchmark was run merely for
consolidation. Source bindings, JSON receipts, runbook syntax, local links and
the branch's changed-path isolation were checked. M/C/P results are accepted
in the stated scalar models; A/E gates remain open. The next concrete task is
the field-size gap described in RESUME.md. No experimental process is left
running, and Issue #27 remains the active research record.
