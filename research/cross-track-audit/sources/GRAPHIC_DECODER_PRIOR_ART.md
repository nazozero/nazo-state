# Prior-art boundary for the fixed sparse-decoder cut reduction

Date: 2026-11-29 UTC. Reviewed root draft:
`complexity/GRAPHIC_DECODER.md`. This review does not address the pending
H=5 UNSAT search and does not import any solver conclusion.

The root's stated model has independent raw coordinates over GF(2), a fixed
hint matrix with column weight at most two, a fixed set of forbidden raw
coordinates for each target, and no extra value-dependent persistent state.
Under those conditions the following steps are valid:

1. The column graph's forbidden edges impose equality on endpoint decoder
   potentials, so connected-component contraction expresses all forbidden
   equations exactly. A nonzero target column is feasible exactly when its
   endpoints are in different components.
2. Hint probes contribute unary vertex costs and allowed raw probes contribute
   nonnegative disagreement-edge costs. Pinning the target orientation and
   the ground value yields a minimum-cut problem. Trying the two feasible
   orientations gives the optimum. Parallel raw columns must retain their
   multiplicity/cost; the draft explicitly does so.
3. On the all-zero transcript of any exact deterministic adaptive decoder,
   the queried linear functionals must span the target. Otherwise a kernel
   vector changes the answer while preserving the entire observed path.
   Thus a fixed linear decoder of no greater cost exists, proving the
   same worst-case optimum for the stated adaptive model.

This is a useful algorithmic specialization within the repository. It does
not create a new general graph-cut optimization technique. Kolmogorov and
Zabih, *What Energy Functions Can Be Minimized via Graph Cuts?*, IEEE TPAMI
26(2), 2004, Theorem 4.1 and Section 4.1, characterize binary pairwise
submodular energies and give the terminal/unary/interaction construction.
Their Definition 6.2 handles pinned variables. The original author PDF was
read at <https://www.cs.cornell.edu/~rdz/Papers/KZ-PAMI04.pdf>.
For the audit's disagreement term, `E00+E11=0<=2c=E01+E10`, so it is a
particularly simple classical graph-representable energy.

The linear-data-structure/circuit correspondence is also prior art; see
Brody–Larsen Lemma 3.3 and Dvir–Golovnev–Weinstein's sparse factorization
discussion, linked in `DYNAMIC_REPRESENTATION_INTERFACES.md`. A bounded search
for sparse retrieval, graphic/cographic codes, index coding and minimum cuts
did not locate an exact prior statement of this hint-plus-forbidden-raw-cell
formulation. That search result does not establish worldwide priority.

Do not infer the same optimum for nonlinear encodings, constrained input
families, randomized expected cost, previously retained transcripts, dynamic
side information or value-dependent metadata. They change the kernel/zero
transcript argument. Nor does optimizing a decoder for fixed G solve the
outer search for G or account for query-support lists, publication, or crashes.

Verdict: source review found no error in the root draft's stated reduction.
The new repository contribution is the exact translation of #18's component
potentials to #19's minimum-probe decoder subproblem, together with its
specified model and verification artifact. Label global originality unresolved.
