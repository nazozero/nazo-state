# Independent small-coordinate audit

Date: 2026-11-29 UTC. This program reconstructs finite geometric predicates supplied for the proposed four-slot rank-equivariant obstruction. It does **not** search the full representation model, invoke a SAT solver, or independently replace the mathematical composition proof.

## Toolchain and reproducibility

The program is a standalone standard-library Rust file with `#![forbid(unsafe_code)]`. It was compiled with Rust 1.100.0, Edition 2024 and warnings denied:

```text
/home/agent/.cargo/bin/rustc +1.100.0 --edition=2024 -O -D warnings coordinate_audit.rs -o coordinate_audit
./coordinate_audit > coordinate-results.json
```

Build and execution returned zero. `audit-manifest.json` preserves the exact absolute commands, Rust commit, source/binary/output identities and result counts. No dependencies, root-tracked files or prior solver artifacts were changed.

## Exact finite universe

The program independently enumerates every injective three-tuple of physical positions 0 through 3 (24 tuples), and every four-position permutation (24 permutations). A full vector maps residue rank to physical position. `target(full,j)` deletes coordinate `j`; distance is coordinate Hamming distance, exactly the number of surviving records whose positions differ in this all-distinct subsystem.

## Checked predicates

### Common centers

For all **576 ordered pairs** of partial vectors `a,b`, it computes every injective `p` with distance at most one from both. It verifies:

- At least two common centers imply `distance(a,b)<=1`.
- If `a!=b` and their distance is one, the common centers are exactly `{a,b}`.
- A vector has four members in its own closed radius-one neighborhood.

The ordered-pair distance counts are `24,72,216,264` at distances 0 through 3. Every pair and its actual common-center set is preserved in the raw JSON, rather than only a passing summary.

### Alternating full layouts

For each of the 24 full layouts `A=(s,x,t,y)`, it enumerates all `B` satisfying

```text
d(target(B,0), target(A,3)) <= 1
d(target(B,3), target(A,0)) <= 1
```

The eligible set is exactly `{(x,s,y,t)}`. In particular, `A=0123` forces `B=1032`. Their relevant common-center sets are exactly

```text
P010 centers = {(s,x,t),(s,y,t)}
P101 centers = {(x,t,y),(x,s,y)}
```

These are coordinate implications. The human proof must separately explain why the full model supplies the stated alternating uniqueness and partial multiplicity premises.

### Middle-pair candidate sets and terminal exclusion

For all 24 assignments of distinct physical positions to `(s,x,t,y)`, let `M={(s,x,t),(s,y,t)}`. Enumerating all full permutations and imposing only the indicated deletion constraints gives:

```text
G0110, deletion ranks 1 and 2:
    {(s,x,y,t),(s,y,x,t)}

G0100, deletion ranks 2 and 3:
    G0110 union {(s,x,t,y),(s,y,t,x)}

G0010, deletion ranks 0 and 1:
    G0110 union {(x,s,y,t),(y,s,x,t)}
```

The program checks the complete sets, not only the listed members. Conditional on both `G0110` candidates being occupied by home word 0110, and `A=(s,x,t,y)` being occupied by home word 0101, the available 0100 set has exactly one member `(s,y,t,x)`. The symmetric 0010 exclusion after occupying `B=(x,s,y,t)` also leaves exactly one candidate.

## Explicit premise guard

The audit confirms an important limitation: either **single** `G0110` candidate already supports both members of `M` at insertion gaps 1 and 2. Local closure between those states therefore does not force both candidates to be selected. The full proof must use its separate `|F0110|>=2` lemma before treating both eligible permutations as occupied. That premise is recorded explicitly in every candidate-set result.

This prevents conflating “there are two eligible candidates” with “both are required.” The terminal contradiction additionally needs the separate lower bound `|F0100|>=2` (or the symmetric 0010 bound) and single-valued decoding. Those are composition premises, not hidden outputs of this coordinate enumerator.

## Evidence identities

- Source SHA-256: `8bdf01dbef0f6921821a8f06f86c3a60afb783e259747b49d2ee1dbab70e6baa`.
- Compiled executable SHA-256: `73e8bbe010ea6337fde28006f436af6f0d71fa1ad4abf375ba253f8ce51bc04c`.
- Complete raw output SHA-256: `8bc07d0936b193cded1b7cc1424499f089949b4a1988edf0210aa74de4175c79`.

`coordinate-results.json` preserves all 576 common-center records, all 24 alternating records, all 24 candidate records and the negative premise guard. `build.stdout`, `build.stderr` and `run.stderr` preserve raw compiler/execution output.

The complete manuscript was subsequently read and independently reviewed at `/workspace/scratch/cc4c10fe9090/rank-four-slot-impossibility.md`, SHA-256 `56029b285e6d8e9b123101035628aa03b49919a9f8041cee81d62b03d1d6522a`. The exact mapping and full dependency-chain review are saved in `/workspace/scratch/cc4c10fe9090/rank-geometry-audit-review.md`. The audit covers Lemmas 1–2 and the coordinate claims in Section 10. Section 8 separately establishes the multiplicity premise identified above. The representation corollary explicitly requires a residue universe with at least four distinct values; this scope clarification did not change any enumerated predicate.
