# A common-center obstruction forces both homogeneous full families to be minimal

Date: 2026-11-29 UTC. Continuation of `homogeneous-layout-analysis.md`, kept separate from the frozen 145-cut source and certificates. No SAT search or repository modification was performed. The lemma below was independently checked by the other mathematical reviewer after the derivation.

## New conclusion

In any feasible four-slot, one-survivor-relocation **rank-equivariant** representation family, the full homogeneous home words `0000` and `1111` each have **exactly two** permitted layouts. Their homogeneous cores must therefore be among the three classified adjacent-transposition cores.

Two edge-type cores would need at least 26 full layouts and are impossible. The only remaining homogeneous configurations are:

- two middle-type cores, requiring at least 22 full layouts;
- one middle-type and one edge-type core, requiring exactly 24 full layouts if feasible.

This is a genuine exclusion of all nonminimal homogeneous cases, not an assumption that their layout counts happen to be two. It does not settle the two remaining configurations or the complete model.

## 1. Common centers of a homogeneous partial family

Fix one home bit `b`. Let `F` denote all permitted full position permutations for home word `bbbb`, and `P` all permitted three-record position vectors for `bbb`.

For an injective three-coordinate vector `c`, define its closed one-move neighborhood

\[
N(c)=\{p:\operatorname{dist}_H(p,c)\le1,\ p\text{ has three distinct positions}\}.
\]

There are four members: `c` itself and the three vectors obtained by moving one of its records to its unused physical position. Define the common-center set

\[
C(P)=\bigcap_{p\in P}N(p).
\]

Equivalently, complete a partial vector with an empty-symbol coordinate and view it as a permutation of three ranks plus the empty symbol. Its neighborhood consists of itself and the three transpositions exchanging the empty symbol with one old rank. This formulation is convenient, but the proof below uses only physical survivor positions.

## 2. Key lemma: a nonempty common-center set implies at most two full layouts

**Lemma.** If `C(P)` is nonempty and every selected full homogeneous layout can delete each of its four records into `P` with at most one survivor relocation, then `|F|<=2`.

**Proof.** Choose a common center and globally relabel physical positions so that

\[
c=(0,1,2),\qquad\text{its unused position is }3.
\]

This is a physical-position permutation, not a change to residue rank. Since every `p in P` is within one move of `c`,

\[
P\subseteq\{012,312,032,013\}.
\]

Take any selected full permutation `pi`. Delete the record occupying physical position `3`; its residue rank may be any `j`. The old survivor-position vector `T_j(pi)` is an injective arrangement of exactly the positions `{0,1,2}`.

To reach center `012` with at most one coordinate change, it must already be `012`: two different permutations of the same three occupied positions cannot differ in exactly one coordinate.

To reach one of the other three star members, its coordinate that becomes `3` necessarily accounts for the one allowed change. All other coordinates must already equal those of the center; the remaining unused member of `{0,1,2}` then fixes the last coordinate too. Thus this route also requires `T_j(pi)=012`.

Consequently every selected full permutation is obtained by inserting physical position `3` into the vector `012` at one of its four rank positions:

\[
F\subseteq\{3012,0312,0132,0123\}.
\]

The first candidate, `3012`, cannot delete its last-ranked record into any member of `{012,312,032,013}`: its target vector is `301`, at distance at least two from each star member. The last candidate, `0123`, cannot delete its first-ranked record into the star: its target vector is `123`, again at distance at least two from every member.

Therefore

\[
\boxed{F\subseteq\{0312,0132\}},
\]

which proves the lemma. Notice that no assumption on `|P|`, no dual two-layout enumeration, and no particular choice of insertion policy were used. Only full-state deletion closure was required after choosing a common center.

### Additional rigidity when the subsystem is closed

The existing two-layout lower bound gives `|F|>=2`, so a closed homogeneous subsystem with a common center must have exactly those two full layouts. The partial vector `312` cannot insert at the largest rank gap into either of them; vector `013` cannot insert at the smallest gap into either. Hence

\[
P\subseteq\{012,032\}.
\]

The partial two-layout lower bound makes this equality. Thus a closed homogeneous subsystem has a common center precisely in the middle-type minimal case, up to a physical-position permutation. The two permitted partial vectors are adjacent by one move into the hole, and each is a common center of the pair.

## 3. A unique opposite-home full word requires a common center

Insert a new residue of home `1-b` at a fixed rank gap `j` into any permitted homogeneous partial state. The resulting normalized full home word has one opposite bit at position `j`.

If this full word had a unique layout `rho`, every `p in P` would have to reach it, because closure applies to every selected partial layout. Its old-record target vector `T_j(rho)` would satisfy

\[
\operatorname{dist}_H(p,T_j(\rho))\le1\qquad\text{for every }p\in P.
\]

That vector is a common center. Thus

\[
\text{some one-opposite-bit full word is unique}
\quad\Longrightarrow\quad C(P)\ne\varnothing.
\]

Taking the contrapositive and using the lemma,

\[
|F|\ge3\quad\Longrightarrow\quad C(P)=\varnothing
\quad\Longrightarrow\quad
\text{all four one-opposite-bit words have at least two layouts}.
\]

Coverage changes “not unique” into “at least two”; it excludes an empty layout family.

## 4. Counting excludes every nonminimal homogeneous full family

Consider the five-word group consisting of one homogeneous word and its four one-opposite-bit words.

- A middle-type minimal homogeneous core has two full layouts and forces two internal opposite-bit words to have at least two each. Its group therefore has at least `2+2+2+1+1=8` layouts.
- An edge-type minimal core has two full layouts and no common center. All four opposite-bit words need at least two, so its group has at least `2+4*2=10` layouts.
- A nonminimal homogeneous family has at least three full layouts. By the new lemma, all four opposite-bit words need at least two, so its group has at least `3+4*2=11` layouts.

The home-0 and home-1 groups are disjoint. The six balanced full words with two home bits of each kind are outside both groups and need at least one layout each. Therefore if either homogeneous full family were nonminimal, the total would be at least

\[
11+8+6=25.
\]

Only `4!=24` visible full permutations exist. Their home assignments must be single-valued, so this is impossible. Both homogeneous families are therefore forced to attain their two-layout minimum.

Two edge cores similarly require `10+10+6=26` and are excluded. The two remaining cases have the lower bounds 22 and 24 stated at the beginning.

## 5. Where rank equivariance enters

All partial states with a homogeneous three-bit home word are members of the same normalized logical family `P`, regardless of which actual residue was removed. Every insertion rank gap applies to every member of this family, using an appropriate increasing embedding of the used residues and the requested new residue.

These identifications are exactly the rank-membership coupling. An uncoupled finite alphabet can use different partial layout families for different missing numeric residues, so the argument cannot be transferred to that model without proving the coupling separately.

Physical-position relabeling, in contrast, is a valid symmetry of both models: it leaves residue order, exact homes, keysets, and relocation counts unchanged.

## 6. Evidence, scope, and remaining step

The three minimal cores and their opposite-home consequences were already checked by the 23-case Rust audit saved alongside `homogeneous-layout-analysis.md`. A separate reviewer independently checked all 2,304 partial/full/gap eligibility comparisons and reproduced those cores. The new common-center lemma was independently checked directly by the survivor-position argument above; it does not rely on taking an enumeration result on trust.

The result excludes a well-defined class of configurations inside the rank-equivariant model. It supplies no full UNSAT verdict and makes no storage-performance or originality-priority claim.

The remaining mathematical task is now sharper: prove a collision or find a compatible family in the middle+middle case, and in the edge+middle case where all 24 full visible permutations would be consumed. Any complete result must also include the mixed-home operations used by that argument; lower occupancy and duplicated residues remain additional obligations for a positive full-model construction.


## CP13 integration and reproduction

The classification note is HOMOGENEOUS_CORES.md; the independent review is
HOMOGENEOUS_REVIEW.md. Original scratch filenames in the signed-by-hash review
are provenance identifiers. Source and complete outputs now live in
reviews/homogeneous/. The two independent audit programs use different physical
representations: position vectors versus literal slot arrays followed by exact
inverse-position comparison. The root rebuilt both with Rust1.100.0/Edition2024,
-D warnings, and reproduced their raw outputs byte for byte; root-replay.json
records the commands/compiler/source/binary/output hashes. A third small root
audit preserves the discarded search for three-full-layout common-center cases.
The elementary proof above supersedes any need to trust that exploratory table.

From this research directory, for example:

```sh
mkdir -p work/homogeneous-replay
/home/agent/.cargo/bin/rustc +1.100.0 --edition=2024 -D warnings -O reviews/homogeneous/rank-star-independent.rs -o work/homogeneous-replay/star
work/homogeneous-replay/star
```

The final table checks all15 nonempty subsets of the normalized four-member
star; exactly one closes, with partials{012,032} and fulls{0132,0312}. This is
finite correctness verification, not a benchmark or a full-model SAT search.
No Lean/kernel formalization of this new theorem is claimed.
