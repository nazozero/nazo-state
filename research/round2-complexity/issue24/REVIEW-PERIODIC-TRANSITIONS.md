# Independent review of periodic aggregate transitions

Date: 2026-11-29, Asia/Shanghai. Reviewer: the #24 future-observability
researcher, separate from this theorem package's author. This is an internal
independent mathematical review. No solver, finite checker, benchmark or
external proof kernel was executed for this review.

Reviewed file: `PERIODIC-TRANSITIONS.md`.

Reviewed SHA256:
`5dacfd5a66edb2be7f5e6c5df85e35fd01443c32efd76b1bc698bbdd08b9bde5`.

Additional static checker review, without execution:
`staged-checkers/verify_periodic_transitions.py`, SHA256
`9a5be2e3292af87b90ee13427caa34c556b0b60c7ea8243f1b07d80f44965cd3`.
Moving this file into `scripts/` without changing its bytes preserves this
review identity.

## Disposition

**Accepted for the stated exact migration model.** The proof separates new
information, new raw traffic, materialized-output work and defect-map
migration. No theorem assumes that a small rank change provides a cheap
conversion. No claim to settle the optimal full representation change is made.

## Independent checks

### Arbitrary target observations from old weighted partition sums

Theorem 1 is necessary and sufficient over any field when each old-coordinate
weight is nonzero. On the zero-input execution, two unread coordinates in
one old block with different normalized target columns admit the stated
two-coordinate perturbation. Every old sum and every probed raw cell remain
unchanged while the target changes. Thus unread coordinates in that block
must lie in one equal-column class. This reasoning permits adaptive read
addresses and nonlinear deterministic exact decoders; nonnegative read costs
give the displayed maximum-saved-weight bound.

The proposed reconstruction attains it. Subtracting the read coordinates'
weighted contributions from an old sum gives the weighted sum of its unread
class. Multiplying by that class's common normalized column gives exactly its
target contribution. This works with zero-cost coordinates, ties, zero target
columns and characteristic two. The class comparison and input-description
work is explicitly excluded from the probe optimum and charged separately.

### Partition rank and periodic specialization

An invertible diagonal rescaling by the old weights reduces both partition
row spaces to block-constant vectors. Their intersection is constant on each
connected component of the bipartite overlap graph, so its dimension is
gamma. Disjoint nonempty partition rows are independent, proving the
information deficit e-gamma. No division by a block size is used, so the
argument includes fields whose characteristic divides the block sizes.

For periods d,e dividing q, the Chinese remainder condition gives an overlap
exactly when the two residue labels agree modulo g=gcd(d,e). Each such
overlap contains q/lcm(d,e) positions per active factor. The graph therefore
has g components, and every old block has a maximum saving of
v*q/lcm(d,e) raw cells. Both delta=e-g and
tau=v*q*(1-g/e) follow. The factor v is required because the model reads
the original factor cells individually; it would change if combined cells
were supplied by an additional maintained representation.

### Constructive optimum and full-transition boundary

Leaving target residues 0 through g-1 unread keeps one equal-sized overlap
class inside every old block. Computing all other target bins reads exactly
tau cells. Equation (5) then obtains each missing bin by subtracting the
known target contributions from the corresponding old modulo-g total.
The formula remains exact in characteristic two. Enumeration as
j=r+t*e avoids scanning coordinates that the plan intends to leave unread.
The O(d+e+tau) arithmetic and e output values are accounted separately.

Changing factor coefficients is correctly treated using normalized-column
classes rather than reusing the unchanged-coefficient formula. A previously
unconstrained active coordinate with a nonzero target column must be read:
a unit-coordinate perturbation proves it. Extra retained summaries would
change this information model and are not excluded by the theorem.

Finally, the support change from a zero defect is the symmetric difference
of the two monomial sets, of size q/d+q/e-2q/lcm(d,e). The report correctly
restricts this to explicit defect storage and does not infer a lower bound
for every possible implicit representation. Aggregate rescue, template
selection, raw-state preservation, publication and live observers are
distinct remaining obligations.

## Static checker checks

The proposed checker builds every candidate read space by adjoining the
corresponding original coordinate rows to the supplied source matrix, then
uses finite-field elimination to test the target rows. This feasibility
oracle does not consult normalized-column classes. Separately, the proposed
planner groups those classes, chooses the maximum saved weight, and decodes
actual target values from old summaries plus the planned reads. The periodic
case also implements the explicit unread-residue completion independently
of the general planner. Zero active factors correctly give empty raw vectors,
zero information deficit and zero new reads.

The restricted-growth partition generator covers every partition for widths
one through four. Its exhaustive binary target-pair count is
4+32+320+3840=4196. The two odd-prime samples have
2*8*(1+2+5+15)=368 matrices, with all old coefficients nonzero. Three
nonnegative cost assignments per matrix include both mixed zero costs and
the all-zero case. Odd-field raw values are bounded deterministic samples,
not exhaustive field vectors; the binary raw states are exhaustive.

The declared aggregate counters were independently recomputed from the loop
bounds, without running the program: 4564 general matrix cases, 13692 weighted
cases, 140 periodic cases (104 active and 36 inactive), 76504 candidate-read
set decisions and 202070 raw-value reconstructions. The rowspace cache can
reuse actual elimination work, so the decision counter should not be read as
the number of independently recomputed echelon matrices. The maximum raw
dimension is eight and the largest mask family has 256 candidates.

No static blocker was found. The script records its own source hash and both
`status: pass` and `all_assertions_passed: true` only after all assertions.
These are reviewed intended outputs, not observed test results. The frozen
runner must record any actual execution separately.

## Limits of this review

The statements concern arbitrary raw values, the one supplied old summary,
fixed field coefficients and the declared raw-read interface. They do not
charge a hardware cache model, prove a new asymptotic result for general
linear-code decoding, or certify fieldwide originality. This review accepts
the parameterized proofs; any later finite implementation check should carry
its own source identity and outcome.
