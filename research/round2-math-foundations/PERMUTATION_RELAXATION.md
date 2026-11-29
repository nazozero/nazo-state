# A constructive witness for the S4 / three-record-face relaxation

Date: 2026-11-29 UTC. Independent mathematical continuation of `origin-model-review.md`. No engine implementation, solver implementation, other branch, or other researcher's candidate was read. No SAT/MILP search was run.

## Result and its exact scope

The proposed necessary S4 neighbor relaxation is **feasible**. More strongly, the 16 full home vectors admit 16 distinct visible permutations and 32 mutually consistent three-record intermediate layouts, one for each edge of the four-dimensional Boolean cube. The union has 48 distinct visible arrays and a single-valued exact-key decoder.

Every full state can delete any of its four records into its assigned three-record face with at most one surviving record relocation. Every selected face can insert either home of its missing residue into the corresponding full state, again with at most one survivor relocation.

This is a witness for a necessary subsystem, **not** a solution of the full `(slots=4,residues=4,moves=1)` model. The subsystem omits insertions that create duplicated residues, deletion from size three to size two, and all lower-layer closure. It therefore rules out a contradiction based solely on the bare S4 neighbor constraints or on those constraints plus consistently decoded deletion/reinsertion faces. An obstruction to the full model must use additional constraints.

The construction happens to use one representative per full home vector and one per face. This is a positive witness choice; it is not an assumption or a normalization theorem for arbitrary representations. Several representatives per keyset remain allowed in the full question.

## 1. Coordinates and allowed relative permutations

Residues and physical positions are both numbered `0,1,2,3`. A permutation `pi` is written as the tuple

\[
(\pi(0),\pi(1),\pi(2),\pi(3)),
\]

mapping **residue to physical position**. It is not the array mapping positions to residues; the latter is its inverse. Composition `ab` means apply `b` first, then `a`.

A home vector is `h=(h0,h1,h2,h3)`. Its integer encoding in the accompanying source/JSON is

\[
H=h_0+2h_1+4h_2+8h_3.
\]

Deleting residue `q` from a full state and optionally moving one survivor into its hole gives a face permutation `rho=pi tau`, where `tau` is identity or a transposition `(q r)`. In a face permutation, the absent residue `q` is only a placeholder for the hole; the other three residues occupy their indicated positions.

Deletion followed by reinsertion of the other home of `q` therefore permits the relative permutations

\[
\pi^{-1}\pi'\in R_q
 =\{\text{three transpositions involving }q\}
 \cup\{\text{six 3-cycles involving }q\}.
\]

Identity is excluded because the resulting exact home assignment changes. Equivalently, the relative permutation moves `q` and moves a total of two or three residues.

## 2. Compact algebraic construction

Use the Klein four subgroup of `S4`:

\[
A=(01)(23),\quad B=(02)(13),\quad C=(03)(12),
\]

with `A B = C` and all three nonidentity elements commuting. Also define

\[
g=(123),\qquad t=(13).
\]

Given a home vector, put

\[
x=h_0,\quad y=h_2,\quad a=h_0\oplus h_1,\quad b=h_2\oplus h_3,
\]

and set

\[
g_0=e,\quad g_1=g,\qquad L_0=C,\quad L_1=A.
\]

The full layout is

\[
\boxed{\pi_h=g_a B^y L_a^x t^b.}
\]

### Injectivity

For fixed `(a,b)`, the choices of `(x,y)` enumerate four distinct elements because `B` and `L_a` are different nonidentity elements of the Klein subgroup and generate it. The four families occupy the distinct cosets

\[
V_4,\quad gV_4,\quad V_4t,\quad gV_4t.
\]

Parity separates the two values of `b`, and `g` is not in `V4`, separating the two values of `a` at the same `b`. Hence all 16 layouts are distinct and all home vectors occur exactly once.

### Home flips

Flipping `h3` changes only `b`, so the relative permutation is always `(13)`, which involves residue `3`.

Flipping `h2` changes `y` and `b`. Since `B=(02)(13)` commutes with `t=(13)`, the relative permutation is always `(02)`, which involves residue `2`.

Flips of `h0` or `h1` change `a` but preserve `b`, and their relative permutations are 3-cycles. To check that they move the required residue, orient each edge from its endpoint with `a=0`:

- For an `h1` flip, the 3-cycle fixes residue `0` when `x xor y=0` and fixes residue `2` otherwise. It therefore always moves residue `1`.
- For an `h0` flip, the 3-cycle fixes residue `3` when `x xor y xor b=0` and fixes residue `1` otherwise. It therefore always moves residue `0`.

These identities follow by substituting the displayed permutations; reversing an edge inverts the 3-cycle and leaves its fixed residue unchanged. Thus all 64 directed home-flip requirements lie in the corresponding `R_q`.

In particular, permutation parity is `h2 xor h3`. It is not necessary for every home-bit flip to change permutation parity. A proposed obstruction assuming such a parity assignment would add an unjustified restriction.

## 3. Explicit full-state table

The tuple in the last column maps residues to positions. Home bits are written in the order `(h0,h1,h2,h3)`, with `h0` first, regardless of the integer encoding convention.

| H | Home vector | pi_h |
|---:|---|---|
| 0 | (0,0,0,0) | (0,1,2,3) |
| 1 | (1,0,0,0) | (2,0,1,3) |
| 2 | (0,1,0,0) | (0,2,3,1) |
| 3 | (1,1,0,0) | (3,2,1,0) |
| 4 | (0,0,1,0) | (2,1,0,3) |
| 5 | (1,0,1,0) | (1,0,2,3) |
| 6 | (0,1,1,0) | (3,2,0,1) |
| 7 | (1,1,1,0) | (1,2,3,0) |
| 8 | (0,0,0,1) | (0,3,2,1) |
| 9 | (1,0,0,1) | (2,3,1,0) |
| 10 | (0,1,0,1) | (0,1,3,2) |
| 11 | (1,1,0,1) | (3,0,1,2) |
| 12 | (0,0,1,1) | (2,3,0,1) |
| 13 | (1,0,1,1) | (1,3,2,0) |
| 14 | (0,1,1,1) | (3,1,0,2) |
| 15 | (1,1,1,1) | (1,0,3,2) |

## 4. Consistent three-record faces

For each missing residue `q`, write `H` with bit `q` zero; its three other bits specify the surviving homes. The face connects full states `H` and `H xor 2^q`. The following tables give `H -> rho` using four-digit shorthand for the residue-to-position tuple. Entry `rho(q)` is the empty position; no record with residue `q` is stored there.

| Missing q | Face table H -> rho |
|---:|---|
| 0 | 0 -> 1023; 2 -> 1230; 4 -> 0123; 6 -> 0231; 8 -> 1320; 10 -> 1032; 12 -> 0321; 14 -> 0132 |
| 1 | 0 -> 0321; 1 -> 2310; 4 -> 2301; 5 -> 1320; 8 -> 0231; 9 -> 3210; 12 -> 3201; 13 -> 1230 |
| 2 | 0 -> 0123; 1 -> 2013; 2 -> 0231; 3 -> 3210; 8 -> 0321; 9 -> 2310; 10 -> 0132; 11 -> 3012 |
| 3 | 0 -> 0123; 1 -> 2013; 2 -> 0231; 3 -> 3210; 4 -> 2103; 5 -> 1023; 6 -> 3201; 7 -> 1230 |

For each endpoint full layout, at most one surviving residue changes physical position on transition to this face. Consequently the face is executable by the corresponding delete operation; reversing the edge executes insertion of the missing exact key. The surviving home bits are identical on both full endpoints and on the face.

For `q=0,1`, the full endpoints differ by a 3-cycle and the intermediate face is uniquely determined. The listed eight faces are pairwise distinct for each `q`. For `q=2,3`, the full endpoints differ by a transposition, giving two possible faces; the table chooses the full permutation of the endpoint whose missing-home bit is zero. Those eight choices are also distinct for each `q`.

Different values of `q` mean different absent residue symbols and therefore different visible projections, even if the placeholder permutation happens to have the same four-digit text. Full and partial projections also differ in occupancy. Thus all 16 full and 32 face states have distinct visible arrays, so there is no home-assignment collision in the mixed union.

## 5. Edge accounting: what has actually been checked

The Boolean cube on 16 home vectors has **32 undirected edges**, or **64 directed home flips**. A home flip is a conceptual delete-then-reinsert route; it is not a primitive one-move update in the original model.

The witness subdivides each of those 32 cube edges with one three-record face. This creates **64 undirected full/face incidences**. Every incidence supports two primitive directions: full-to-face deletion and face-to-full insertion. Therefore the constructed subsystem supports **128 directed primitive transitions**, each with at most one surviving exact-key relocation.

The audit does not confuse a home flip with a one-move primitive operation. A home flip uses two primitive operations and may change two or three total record positions across the endpoints. The relocation bound is checked separately on each full/face incidence by comparing only positions of the three surviving exact identities.

## 6. Reproducible fixed-witness verification

Files, outside the repository:

- `permutation_relaxation_audit.rs`: standalone safe Rust source, Edition 2024, standard library only. It performs no search and invokes no solver.
- `permutation_relaxation_results.json`: direct program output, including the complete full/face witness arrays and checks.

The verifier independently checks:

1. Each table entry is a permutation and the 16 full entries are distinct.
2. The full table equals the compact algebraic formula.
3. All 64 directed home flips have an allowed relative permutation; the exact `(02)` and `(13)` identities are checked for residues 2 and 3.
4. For every face and both full endpoints, at most one surviving residue changes position.
5. The visible projection and exact-key assignment of every full/partial state are materialized into a shared map. No conflicting assignments occur, and the map contains exactly 48 visible arrays.

Compiler observed for this research session:

```text
rustc 1.100.0 (0ef1bc386 2026-11-09)
commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a
host: x86_64-unknown-linux-gnu
LLVM version: 23.1.5
```

Reproduction:

```sh
/home/agent/.cargo/bin/rustc +1.100.0 --edition=2024 -O permutation_relaxation_audit.rs -o permutation_relaxation_audit
./permutation_relaxation_audit > permutation_relaxation_results.json
```

Compilation and execution returned exit status 0. The result records 16 full states, 32 partial states, 48 distinct visible projections, 64 directed flip checks, 64 full/face incidences, 128 supported directed primitive transitions, zero decoder conflicts, and a maximum of one survivor relocation. It explicitly records that duplicate residues, size-two/lower closure, and the full model were not decided. No timing is used as performance evidence.

## 7. Discovery record and failed restricted construction

The construction was found by analyzing the normal Klein subgroup and performing a tiny fixed-size enumeration of algebraic coset parameters in an orchestration cell. The exploratory run evaluated 120 structured assignments, not a full-model solver. The accepted claim depends only on the explicit formula/table and the independently compiled Rust fixed-witness checks above.

One attempted four-coset arrangement used three even cosets and one odd coset, with the cube colors `(h0 xor h1,h2 xor h3)`. Under the chosen cross-coset matching assignments, writing the odd-coset layout as `D(x,y)=d B^x C^y` forced neighboring layouts `P01=D(13)` and `P10=D(03)`. The remaining `P00` would have had to satisfy `P00(q) != D(1)` for all four residues `q`, impossible for a permutation. This rejects that particular coset parameterization only. It is not an impossibility proof for the relaxation. The successful construction instead uses two even and two odd cosets and a common `B` factor.

No mathematical priority claim is made for this small group construction. It supplies a reproducible positive result for this project's necessary relaxation and prevents an incorrect negative inference from that relaxation.

## 8. Remaining mathematical question

The next constraints are the omitted ones: three-record deletion into two-record states, insertion back from such lower states, and states containing both homes of a residue. Those constraints may require additional representations of existing logical sets and may make this particular 48-state subsystem impossible to extend. Nothing in this witness asserts that an extension exists.

The full `(4,4,1)` instance remains undecided by these notes. The positive relaxation witness is ready to be used as an independent anchor, a proof-extraction guide, or a falsification of proposed parity/Hall obstructions that use only the constraints verified here.
