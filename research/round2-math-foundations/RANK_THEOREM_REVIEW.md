# Independent final-chain review: four-slot rank-equivariant obstruction

Date: 2026-11-29 UTC. **Final independent review: accepted within the stated scope.** All 497 lines of the frozen author's manuscript were read, including the finite theorem, every analytic dependency, the representation corollary, and the verification limitations. No logical gap was found in that chain.

Reviewed manuscript: `rank-four-slot-impossibility.md`.

Reviewed manuscript SHA-256: `56029b285e6d8e9b123101035628aa03b49919a9f8041cee81d62b03d1d6522a`.

Scope correction reviewed before final checkpoint: the residue universe must contain at least four distinct elements. This was correctly requested by the algorithms reviewer. The exact amendment adds that qualification in the model and representation corollary; reversing precisely those two textual additions reproduces the earlier fully read manuscript hash `5cb52c6f945c4b79993ec0bbdc61a2e0050d2cfdb871c3f520f39135ea0ba92f`. The finite theorem and every proof step are unchanged. This review accepts the corrected scope and makes no claim about universes of fewer than four residues.

This review binds only to that exact manuscript. The separate finite geometry audits support conventions and small case calculations; they do not substitute for the analytic dependency review.

## The precise reviewed theorem

The manuscript first proves a finite combinatorial theorem: no eight partial-layout families and sixteen full-layout families can simultaneously have nonempty coverage, within-layer decoder disjointness, and the stated two-way closure at every deleted rank. This finite statement assumes one common normalized partial family per three-bit home word across all four missing-rank contexts; it assumes no further equivariance across different full four-residue sets. Every proof step uses only these finite hypotheses.

Its representation corollary states that there is no representation family satisfying all of the following:

1. Four fixed physical slots hold immutable visible residues and opaque associated values; home bits are decoded from the visible array and hole pattern without additional metadata.
2. The residue universe contains at least four distinct elements. Every exact key is `(residue,home)`, with home in `{0,1}`. Different exact identities retain their value associations.
3. All legal sets and indicated insertions/deletions are supported. A primitive operation changes the physical position of at most one surviving exact identity.
4. The active exact-layout family is invariant under increasing relabeling of its used residues: membership depends only on their ranks, homes and physical positions.

The contradiction already occurs in the distinct-residue full/three-record subsystem, with coverage and all relevant transitions between those two occupancies. Duplicate residues and lower-occupancy transition constraints are not needed beyond supplying coverage.

This is a mathematical obstruction for a stated model. It is not a claim that arbitrary state stores cannot omit an explicit home bit, nor a complexity or hardware-performance theorem. The earlier capped SAT runs remain computational **no-verdict** records; the proposed negative conclusion comes from this separate proof chain.

## 1. Basic modeling checks

Full position vectors list the physical position of each increasing residue rank. A three-record position vector is injective and omits one of four positions. Deleting rank `j` from full vector `pi` gives the old survivor-position vector `T_j(pi)`.

An eligible completed deletion/insertion has Hamming distance at most one between these survivor-position vectors. Rank normalization renames the old identities but does not move them. The proof never charges a new/deleted record as a survivor, and never regards an exchange of two opaque live records as one move.

For a fixed actual four-residue set, the 16 full home words have pairwise disjoint visible-layout families, drawn from only 24 position permutations. An array cannot simultaneously decode to two different home words. No premise assumes a single layout per word or requires every visible array to be used; these properties are derived only when the budget forces them.

Rank equivariance is used to identify the partial family on each different missing-rank triple after normalization. This is why the same partial layout must support multiple insertion-gap contexts. Without that premise, these identifications are unavailable in the rank theorem as stated.

## 2. Dependency audit and absence of circularity

| Step | Independently checked content | Evidence |
|---|---|---|
| A | Each homogeneous full and partial family has at least two layouts. Extreme deletion vectors differ in three coordinates. | Triangle inequality and nonempty coverage. |
| B | A homogeneous full family of size two has exactly one of three normalized cores: adjacent swaps `(01)`, `(12)`, `(23)`, each with its forced two partial layouts. | The seven-case extreme reduction, all rejected cases, and an independent complete 23-case Rust table. |
| C | Any common injective radius-one center of a homogeneous partial family forces its full family to have at most two layouts. | Delete the record at the center's hole, then reject the two extreme completions. |
| D | A nonminimal homogeneous group needs at least 11 full layouts; any other group needs at least eight. Thus both homogeneous full families are minimal. | Common-target identity, Step B, and `11+8+6>24`. |
| E | An edge core forces a balanced home word to need two layouts and therefore exceeds the available full-layout budget. | Explicit mixed-family determination and decoder collision; `10+8+7>24`. |
| F | For a middle core, the mixed partial word `010` needs at least two layouts; by complement so does `101`. | A supposed singleton forces full layouts whose homogeneous deletions collide with the middle core. |
| G | The balanced full words `0110` and `1001` each need at least two layouts. | A supposed singleton forces the mixed partial family to coincide visibly with its homogeneous partial family. |
| H | The full budget is exactly exhausted: eight words have two layouts and eight have one. In particular `0101` and `1010` are singletons. | Steps B–G and the disjoint 24-permutation capacity. |
| I | Those two singleton alternating words force the final visible-layout collision below. | Elementary proof plus a separate 576-pair geometry audit. |

The order is important. Step F uses only the internal single-opposite full multiplicity bounds from a middle core; it does not use alternating-word uniqueness. Step G uses Step F and those same lower bounds; it does not assume the final 24-layout saturation. Alternating-word uniqueness is first derived in Step H and then used in Step I. The common-center lemma does not rely on the supplemental dual two-partial enumeration. No assumption from the desired final contradiction is used to obtain an earlier lower bound.

Detailed prior independent reviews are preserved separately:

- `HOMOGENEOUS_CORE_INDEPENDENT_REVIEW.md`: core classification, star identity/intersections, common-center theorem and nonminimal exclusion.
- `EDGE_CORE_ELIMINATION_REVIEW.md`: edge exclusion with its run-three lemma and required rank-reversal symmetry.
- `MIDDLE_CORE_BUDGET_REVIEW.md`: mixed-partial multiplicities, balanced-word multiplicities, and exact saturation.

The original 23-case core table and the independent slot-array checker agree on every maximal partial family, failed deletion obligation classification and possible unique opposite-home target set. The graph and common-center arguments have elementary proofs in the first review; the finite checks guard conventions and the small classification.

## 3. The shorter final contradiction

Let the unique full layout of word `0101` be `A`, and that of `1010` be `B`. The mixed partial families `P_010` and `P_101` each contain at least two layouts.

Every member of `P_010` must insert a home-1 record at the last gap into `A`, and at the first gap into `B`. Thus it is a common injective radius-one center of `T_3(A)` and `T_0(B)`. Similarly, every member of `P_101` is a common center of `T_0(A)` and `T_3(B)`.

Two distinct injective three-position vectors with two or more common radius-one centers must differ in at most one coordinate. This follows from the previously proved closed-star intersection classification. Equivalently, at distance two the only potential cross-centers include at most one injective vector because only four physical positions are available; at distance three there is no center.

Consequently

\[
d_H(T_3(A),T_0(B))\le1,\qquad
d_H(T_0(A),T_3(B))\le1.
\]

Normalize physical positions so `A=0123`, and write `B=(b_0,b_1,b_2,b_3)`. The first inequality gives at least two matches among

\[
b_1=0,\quad b_2=1,\quad b_3=2,
\]

and the second at least two among

\[
b_0=1,\quad b_1=2,\quad b_2=3.
\]

The two tests on `b_1` are mutually exclusive, as are the two tests on `b_2`. Four matches are therefore possible only if `b_0=1`, `b_3=2`, and one test on each remaining coordinate holds. Injectivity then forces `b_1=0`, `b_2=3`. Hence `B=1032`.

Returning to arbitrary physical labels, write

\[
A=(s,x,t,y),\qquad B=(x,s,y,t).
\]

The common injective centers of `T_3(A)=(s,x,t)` and `T_0(B)=(s,y,t)` are exactly those two vectors. Since the partial family contains at least two,

\[
P_{010}=\{(s,x,t),(s,y,t)\}.
\]

### The balanced word occupies two of four candidates

Any full layout of `0110` must delete either of its inner home-1 records into `P_010`. Its first physical position must be `s`: otherwise both deletion targets need their other coordinates to match, forcing a repeated physical position. The same reasoning forces its last position to be `t`. Therefore

\[
F_{0110}\subseteq\{(s,x,y,t),(s,y,x,t)\}.
\]

The earlier bound `|F_0110|>=2` makes this equality.

Any full layout of `0100` must delete either of its final two zeros into the same `P_010`. Its first position must again be `s`; otherwise both remaining last coordinates would need to equal `t`, violating injectivity. Its second position must be `x` or `y`. Thus it has only four candidates:

\[
F_{0100}\subseteq
\{(s,x,y,t),(s,x,t,y),(s,y,x,t),(s,y,t,x)\}.
\]

Two candidates are already assigned to `0110`. A third, `(s,x,t,y)`, is precisely `A`, already assigned to `0101`. Decoder uniqueness leaves at most one candidate for `0100`, contradicting its established need for at least two layouts.

In normalized coordinates, the collision is particularly transparent:

| Home word | Already required or remaining full layouts |
|---|---|
| `0101` | `0123` |
| `0110` | Both `0132` and `0312` |
| `0100` | Its deletion-compatible candidates are only `0123`, `0132`, `0312`, `0321`; only `0321` is unassigned, but at least two are required. |

This completes the rank-subsystem contradiction. It is shorter than continuing through `F_0010` to force coordinates against the homogeneous partial core; that longer argument is not needed for the final conclusion.

## 4. Independent terminal-geometry audit

`final_rank_collision_audit.rs` is a separate standard-library-only Rust program with `#![forbid(unsafe_code)]`. It checks all 24 choices of `A` and all 24 choices of `B`, computing common centers directly from the 24 injective partial position vectors.

Observed results:

- All 576 pairs checked.
- Exactly 24 pairs satisfy both at-least-two-common-center requirements: one `B=(x,s,y,t)` per `A=(s,x,t,y)`.
- Each resulting `P_010` has exactly the two claimed members.
- Every `F_0110` deletion-compatible candidate set has exactly the two claimed layouts.
- Every `F_0100` deletion-compatible candidate set has exactly four layouts.
- Removing the two `0110` layouts and `A` leaves exactly one candidate in every case.

The program does not search over representation families and does not establish the earlier multiplicity assumptions by itself. It independently checks the terminal finite geometry under those already proved assumptions. No SAT solver is used.

Compilation and execution both returned zero with Rust 1.100.0, Edition 2024, and warnings denied:

```sh
/home/agent/.cargo/bin/rustc +1.100.0 --edition=2024 -D warnings -O final_rank_collision_audit.rs -o final_rank_collision_audit
./final_rank_collision_audit > final-rank-collision-results.json
```

All assertions passed and the raw JSON parses. Compiler identity and SHA-256 hashes of the source, binary, raw output, manuscript, and this review are retained in `final-rank-independent-manifest.json`.

## 5. Verification level and scope boundary

This is an independently reviewed elementary finite proof chain, with separate Rust enumerations of its small classification and terminal geometry. It has not been translated into Lean or replayed by a theorem-prover kernel. It is also not a successful replay of any capped native SAT proof. These evidence categories must remain separate.

The rank proof establishes a negative result for four slots and at most one surviving-identity relocation, with the precise contextual rank-family assumptions above. It does not decide a fixed four-residue model without that coupling. It gives no performance comparison against Baseline, Valkey or Kevy, and no reason to change those engines. Any extension to arbitrary numeric residue dependence, a larger finite universe, extra metadata, a different relocation budget or a different slot count needs its own argument. A proposed Ramsey extension is being reviewed separately; it is not silently incorporated into this manuscript acceptance.
