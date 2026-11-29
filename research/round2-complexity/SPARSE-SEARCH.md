# Finite sparse linear-code search: k=3, d=1, H=5

Historical solver status: **one bounded call completed; Z3 reported UNSAT without its own independently checked certificate**. The preparation state was published in commit `d930cbb82ed8dc4d8a9fb1efe741c20e93fad651` before the call. The record below remains unchanged as a solver history.

**Continuation C11:** a separate graphic reduction and complete 96-case,
9,047-node certificate now prove nonexistence for this exact finite model.
Both BFS and standalone GF(2)-rank replays pass; no Z3 result is a premise.
See `GRAPHIC-OBSTRUCTION.md` and `MODEL.md` §6. The exact optimum with
column weight at most two is H=6. This does not retroactively turn the old
solver output into a verified solver proof, and it makes no originality claim.

## 1. Exact question

There are L=C(6,3)=20 independent bits x_T, one per three-element subset T of {0,...,5}, in lexicographic tuple order. Let j(S,T)=|S minus T|. Store the raw bits and five linear hints y=Gx over GF(2). Each of the 20 columns of the 5-by-20 matrix G must have Hamming weight at most two. Query S may observe all five hints and any raw bits with j(S,T)>1, but neither its own raw bit nor a distance-one raw bit. No other value-dependent metadata, transcript, input restriction or nonlinear encoding is supplied.

The search asks whether any such fixed G supports exact recovery of every x_S. It does not ask whether H=5 is optimal among unrestricted codes, whether every H=5 code can have sparse columns, or whether a resulting code beats an ordinary direct indexed load. A nonzero delta at T changes popcount(G_T) hint bits in this representation; the separately stored raw word must also be changed.

## 2. Necessary and sufficient equations

For each S introduce a decoder vector q_S in GF(2)^5. The exact constraints are

    dot(q_S, G_S) = 1,
    dot(q_S, G_T) = 0  for T != S and j(S,T) <= 1.

The remaining coefficients are unrestricted. If these equations hold, recover

    x_S = dot(q_S, y)
          XOR sum_{T: j(S,T)>1} dot(q_S, G_T) * x_T.

Every forbidden coefficient cancels or is zero, and the target coefficient is one. Conversely, let A_S be the linear map consisting of the five hints and all available raw bits. Exact recovery, even by a nonlinear decoder, requires ker(A_S) to be contained in ker(e_S). Otherwise two indistinguishable inputs demand different answers. For finite-dimensional GF(2) vector spaces, this kernel containment means e_S belongs to the row span of A_S, yielding the displayed q_S and raw correction coefficients. Thus the search condition covers arbitrary decoders of this fixed linear encoding.

There are 100 Boolean G entries and 100 Boolean q entries. Each query has nine distance-one neighbors, so there are 20 diagonal and 180 off-diagonal parity equations. Every column is explicitly nonzero (also implied by its diagonal equation), with a pseudo-Boolean upper bound of two. Empty or dependent hint rows are permitted. The script imposes no full-rank constraint that might remove a valid witness.

The optional first-column symmetry rule fixes its mask to either 00001 or 00011. This is sound because row permutations preserve both correctness and column weights, and every nonzero weight-one/two column can be moved into one of those forms. General invertible row operations are **not** used as a symmetry: they need not preserve update fanout.

## 3. Independent witness validation

The SAT encoder computes distances with integer masks. The checker separately enumerates Python sets and defines the unavailable coordinates by intersection size at least two. It does not import Z3 or trust returned q vectors. For each query it builds and solves the five-variable linear system by integer Gaussian elimination, then checks all 20 basis inputs against the full recovery equation. It also checks every solver-returned decoder and an independently enumerated minimum-payload-read decoder. Each decoder family contributes 400 exact basis checks, not random testing.

The checker records per-query hint plus raw-word read counts and each column's update weight. Routing/support storage, coherent publication, allocation and CPU cost are outside these counts. The construction is scalar GF(2), and its linear identity can be applied bitwise to words; that does not produce a borrowed reference to an arbitrary native Rust value.

## 4. Reproducible execution and interruption status

Python observed: 3.12.14. The environment initially lacked Z3; a normal user-level `python -m pip install z3-solver` installed **z3-solver 5.4.1.0**. No elevated permission was used. At the preparation checkpoint the model had not been solved; the one subsequent result is recorded in Section 6.

From the repository root, inspect without solving:

```sh
python research/round2-complexity/scripts/search_sparse_code.py plan
```

After the parent publishes the preparation checkpoint, make one call with at most 30,000 milliseconds requested from Z3:

```sh
python research/round2-complexity/scripts/search_sparse_code.py solve --timeout-ms 30000 --seed 0
```

Before `solver.check()`, the script writes the full SMT2 formula, its SHA256, script SHA256, parameters, versions and `prepared_not_completed` status to `evidence/sparse-code.json`. It then records wall time, Z3 statistics, result, and any witness and checker output. An interrupted prepared record is not a result. An existing output is protected from replacement unless `--replace` is explicitly passed after preserving a checkpoint.

Recheck a SAT witness with standard-library Python only:

```sh
python research/round2-complexity/scripts/search_sparse_code.py check
```

SAT plus a passed checker establishes finite existence. An `unknown` or timeout leaves the question unresolved. An UNSAT result is labeled as a Z3 report unless a separate checkable certificate or independent proof is subsequently obtained. No such certificate or proof exists at this preparation checkpoint.

## 5. Prior art and precise novelty boundary

This is a sparse-factor version of established scalar linear index coding. With side-information graph B connecting pairs at Johnson distance greater than one, the matrix M=QG has diagonal ones and zeros outside B. Minimizing unrestricted encoding length is the classical minrank problem. Here we add a bound on column weights of the particular factor G, so a low-rank fitting matrix alone does not certify the update cost.

Primary sources inspected on 2026-11-29:

1. Bar-Yossef, Birk, Jayram and Kol, **Index Coding with Side Information**, original full paper, Theorem 5 and Section III, pp. 4-5: [author-hosted PDF](https://webee.technion.ac.il/people/zivby/papers/indexing/indexing.full.pdf). It characterizes optimal scalar binary linear encoding by minrank and explicitly compares with clique-cover coding. This already rules out treating the QG factorization or linear decoding condition as original.
2. Blasiak, Kleinberg and Lubetzky, **Index Coding via Linear Programming**, Section 2.4 and proof near p. 23: [author-hosted PDF](https://www.cs.cornell.edu/~ablasiak/papers/bkl-beta.pdf). It uses the binary intersection matrix M_{A,B}=|A intersection B| mod 2 and its factorization through set incidence vectors. For the present triples, the familiar six-coordinate incidence construction has diagonal one and zeros at distance one, but its column weight is three, so it is not a witness for H=5 and weight two.
3. William Linz, **L-Systems and the Lovasz Number**, Combinatorica 45, article 12 (2025), Section 3 and Proposition 3.4: [original journal article](https://link.springer.com/article/10.1007/s00493-025-00136-4). It records inclusion-matrix minrank bounds for generalized Johnson graphs and connects earlier Frankl-Wilson, Lubetzky-Stav and Haviv constructions. The cited asymptotic/general statement does not settle this additional finite sparse-factor constraint.

Searches for an exact published optimum for this H=5, column-weight-two instance did not locate one. That is a gap in this bounded literature search, not evidence of originality. The parent's already completed one-update coloring result is a separate finite question and is not recomputed here.

## 6. First bounded result and next action

After the parent published the preparation checkpoint and explicitly authorized one call, the command above was executed once, with no script edits and no retry:

| Item | Recorded value |
| --- | --- |
| Started (UTC) | 2026-11-29T01:39:38.362218+00:00 |
| Solver | Z3 5.4.1; package z3-solver 5.4.1.0 |
| Seed / requested timeout | 0 / 30,000 ms |
| Symmetry | First column equals mask 1 or 3, justified by row permutations |
| Returned status | UNSAT |
| Time inside solver call | 26.287869596 seconds |
| Script SHA256 | 599c53be54ca2f0c1dfcb68f8ad32b02839f3485fd34d2bda84ad7418c43fce8 |
| SMT2 SHA256 | 05a892839b57102b977bb2bffd899e0aea45ff7cb53ef006d9120196bbed0d8b |
| Independent UNSAT certificate | Not available / not checked |

The complete prepared formula and final statistics/status are saved in `evidence/sparse-code.json`. The process exited normally and was stopped before the parent's performance measurement window. No SAT witness exists in this result, so the pure Python witness-check action is inapplicable; it must not be reported as an independent verification of UNSAT.

The supported statement is that this specific saved solver encoding returned UNSAT. The remaining steps would be an independently checkable UNSAT certificate, a mathematically transparent obstruction, or a separately reviewed exact search. None has been executed for this result. The solver result does not settle unrestricted five-hint encodings, other fields, vector/nonlinear codes, or another sparsity budget. No retry is authorized before the parent reviews this result, and none is planned during hardware measurement.
