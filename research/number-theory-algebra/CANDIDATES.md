# Constructive candidates and rejection obligations

All names below are descriptive. Originality is unestablished. The inspected
2026 sources and precise validation status are in `sources/`. None of these
finite algorithms requires assuming an unverified BSD/Hodge claim is true.

## C1 — dynamic interpolation for exact page location

Fix B=8 slots, field F251, and a stable prehash for each exact key. Each occupied
slot retains the full key and native value. Residue collisions are permitted.
For the m distinct residues R, choose one physical representative per residue,
and let its label be its slot index plus one. Retain

    P(X) = product over r in R of (X-r),
    degree Q < m, Q(r) = representative_label(r).

A read evaluates Q at the query residue. A representative-mask check rejects
labels that do not name representatives, then full key equality is mandatory.
If the residue has multiple members, a mismatch searches that collision group.
No fingerprint or polynomial equality is allowed to replace full-key equality.

For a new residue r and its label l, use

    Q_new = Q + ((l-Q(r))/P(r)) P,
    P_new = (X-r) P.

All old root values are unchanged and the new root gets l. Deleting the last
member of r uses P_new=P/(X-r) and Q_new=Q mod P_new. Changing a representative
uses H=P/(X-r) and Q_new=Q+(l_new-l_old)H/H(r). Every denominator is nonzero
because the roots are distinct in a field. Deleting the sole root sets P=1,Q=0.

This replaces some slot-search loads with field arithmetic. Query and mutation
both cost O(B) field operations, plus exact collision work; values need not move
when another slot changes. Native payload size is independent of field size.
This is a bounded-page construction, not a general dictionary or concurrency
scheme. Characteristic polynomials, interpolation, retrieval and rank-one
updates have prior art. The performance hypothesis is not a novelty result.

**Strong adverse case:** m=1 gives constant Q; all 250 other residues name the
one representative. There is no valid claim that Q is a uniform random hash.
Ordinary byte tags reject most such misses before inspecting payload keys.

## C2 — select a residual polynomial to reject misses

There is a precise extension worth falsifying rather than assuming C1 is the
only algebraic option. Keep the same roots and representative-label set L,
but choose c in F251 and evaluate Q_c=Q+cP. On every present residue Q_c=Q.
For an absent residue x, P(x) is nonzero, so c -> Q(x)+cP(x) is a bijection.
If F(c) counts absent residues mapped into L, then

    sum over c of F(c) = (251-m)m,
    min F(c) <= floor((251-m)m/251) = m-1  (1 <= m <= 8).

This is a proved finite averaging bound, not a uniform workload assumption.
Absent full keys may still have a present residue: all m such residues require
verification. Thus at most 2m-1 field residues trigger representative candidate-key
inspection after tuning, not m-1 in total. Native values are stored separately;
a failed full-key comparison need not access them. The bound tests the actual
representative mask, not all occupied/nonrepresentative slots.

The selector constructs a 251-bin histogram. For every x outside R and every
label l in L, increment the bin c=(l-Q(x))/P(x), then choose a minimum bin.
Polynomial evaluations and the histogram cost O(251*m) field operations with
explicit inversion costs (or batch inversion). Tuning is charged after every
keyset/label change for the dynamic variant. Extra coefficients, scratch memory,
and cleanup are not free. Value-only replacement needs no retuning. The final
measured implementation uses proven first-optimal closed forms at m=1 (c=1)
and m=2 (c=0), so those cases do not run the histogram. Its P/Q-plus-H wrapper
is a tested representation, not an inherent space requirement: the proof also
describes retaining P and H alone.

The finite bound is independently derived here; its primitives are established
universal-family averaging/interpolation. A prior-art search has not certified
originality. It may fail because extra arithmetic and retuning cost exceed the
saved key loads. Measure both read savings and construction/mutation costs;
report a break-even only if both matched measurements support it.

## C3 — balanced local layout moves

The inspected CM-Hodge work contains a constructive balancing/switching step.
Its storage translation needs every intermediate placement to remain legal.
For keys a,b,c allowed in {0,1},{1,2},{2,0}, the two full matchings differ by a
three-key cycle and no legal two-key swap exists. Chordless 2k-cycles require
k simultaneous moves between their only two full placements. This rules out
the proposed constant two-key repair under this strict no-slack model.
Long alternating paths/cycles and overflow are known matching/cuckoo methods;
they change the cost/space premise. This is a scoped rejection, not a universal
dynamic-layout lower bound.

## C4 — no-carry sphere addresses

The RH development contains a finite Behrend-type construction: equal-norm digit
vectors encoded in a sufficiently large base avoid short weighted relations.
The source credits older constructions. Exact enumeration gives six selected
addresses in a 512-address universe for the small parameters in `finite_models.py`.
The set {0,4,9} is progression-free but has two equal residues modulo four.
Thus avoiding additive progressions does not imply avoiding cache-bank conflicts.
A dense rank dictionary would reintroduce localization work. Reject the general
storage-speedup inference; retain the construction and failure witness.

## C5 — sparse linear state coding

Sparse query rows do not imply sparse dynamic repair. Over F2, equations
v_i=z_i+z_(i+1), v_last=z_last have at most two cells per query, yet changing
only v_last changes every materialized z_i. Fixed invertible A forces
delta_z=A_inverse*delta_v. The support of the inverse column is a write lower
bound for this particular explicit representation. Auxiliary logs or lazy
corrections change the representation and must charge their read/drain costs.

## C6 — small arithmetic certificates

Equal cardinality, sum and square sum do not imply equal sets: {0,4,5} and
{1,2,6} share (3,9,41). Over F17, {1,13,15} and {2,3,7} share count, sum and
product. Over Z/8, (5-1)(5-3)=0 although 5 is not in {1,3}; wrapping multiplication
does not preserve field-root membership. These reject exact-state replacement,
not probabilistic filtering with verification.

The concrete witnesses, complete finite sweep and C2 checks are executable in
`finite_models.py`; their raw output is retained in `results/finite-models.json`.
They are exact finite checks and hand proofs, not a Lean verification of our
whole prototype or a proof that no future mathematical transfer can work.

## C7 — characterize the sparse-query / sparse-update boundary

The C5 failure was extended into an exact theorem for fixed, square, invertible
binary encodings with at most two query cells and no redundancy or lazy state.
Rows define edges of a grounded tree; inverse columns are the cut indicators
away from ground. The largest required update support is exactly the largest
component after removing ground. A uniform t-cell update bound therefore forces
independent blocks of size at most t. This is a model-specific corollary of known
incidence-matrix facts, not a certified new general lower bound.

Two explicit counterexamples prevent overgeneralization: a three-probe
square-zero shear has a sparse inverse and arbitrarily large connected coupling;
one redundant stored cell permits an arbitrarily large two-probe star with
one-cell updates. Both retain direct-array domination when the queried logical
coordinate is already known. They do not solve arbitrary exact key location.

The full proof, source audit and Rust1.100 finite certificate are in
[SPARSE_BOUNDARY.md](SPARSE_BOUNDARY.md). The checker exhausted 57,501 distinct
row sets through n=6, compared 107,877 inverse columns in 18,248 invertible
cases, and checked both scope-counterexample families. These are correctness
certificates, not additional performance experiments.

## C8 — exact insertion repair with redundancy

For a fixed binary system, appending a row while keeping all old values requires
`A u=0, a u=b-a z`. With rows of support at most two, the old nullspace consists
of constant shifts on ungrounded graph components. A nonzero residual joining
two free components costs exactly the smaller component; joining fixed ground
costs the entire free component. A dependent row can accept only residual zero.

Balanced components can force linear coordinate changes even with redundancy
remaining, and deletion/reinsertion can repeat that cost. Minimum-component
repair has the tight insert-only total bound `(M/2) log2 M + M`, but this is known
weighted merging, not a new fast general dictionary. Packed coordinates,
restricted slot labels and flexible key-to-row choices change the applicable
model and cannot be omitted.

[SPARSE_REPAIR.md](SPARSE_REPAIR.md) provides the full proof, primary-source audit,
independent adversarial review and Rust1.100 certificate. The exact comparison
of a graph formula against brute-force kernel repair covers1,646,644 residual
cases at M<=6. Larger balanced trajectories are constructive checks, not full
state enumeration or hardware timing. This route supplies a precise rejection
rule and missing-construction question, not an engine candidate.

## Post-diagnostic decision

The frozen C1/C2 implementations failed the strongest matched-control screen:
zero strict median wins out of 128 phase cells each, and no lifecycle win out
of sixteen each. Preserve the valid mathematical bounds and explicit failures;
do not integrate these kernels. This rejects these measured implementations,
not every polynomial representation. See [RESULTS.md](RESULTS.md) for full
evidence and the exclusive-resource / engine-equivalence gates still outstanding.

