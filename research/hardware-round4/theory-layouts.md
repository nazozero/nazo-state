# Hardware costs inside an exact closed representation family

Date: 2026-11-29, Asia/Shanghai. This is a mathematical extension and executable
sequential prototype, not a general storage-engine performance claim.

## 1. Fixed inputs and retained guarantees

Issue #26 checkpoint `9ab062fb5cf074a67ec35a49772ce7c636f48e9d`, especially
`research/exact-orbits/orbits/RANK_TWO_THEOREM.md`, supplies a 79-state normalized
family W. Its pullback to four concrete residues contains 273 physical states.
Every legal insertion/deletion has an exact successor in W using at most two
survivor transfers directly into vacancies. All occupancy levels, repeated
residues, both exact homes and native value identity are included.

The complete one-move obstruction is in Issue #16 checkpoint
`01e9e2854fe21bc0289307db580907ab8b51921b`, not its older partial CP13 report.
It requires four slots, at least four distinct residues, an immutable residue
and hidden home bit per record, opaque values, complete operations, and uniform
rank-equivariant membership. Numeric non-equivariant finite models remain outside
that theorem. No hardware-cost conclusion follows from the movement lower bound.

Let E(s,a) denote **all** successors in W implementing request a exactly with at
most two direct survivor-to-vacancy transfers and no two-survivor exchange cycle.
The parent controller chooses minimum survivor count and then lexicographic order.
That choice is not part of the closure theorem: it is one admissible policy.

## 2. Closed-family cost reselection theorem

**Theorem A.** For each valid physical state s, legal request a, and current
hardware geometry g, assign any finite real cost C_g(s,a,t) to every t in E(s,a).
Choosing any minimum-cost t preserves exact decoding, full capacity, native
identity and the two-transfer bound for every finite legal request sequence.
No additional persistent selector is required if g and the selected plan are
computed from the current physical objects and discarded after the operation.

**Proof.** E(s,a) is nonempty and finite by the parent certificate. Therefore a
minimum exists. Every member has the exact requested logical map and preserves
each surviving native identity. Its acyclic transfer graph has the parent's
vacancy execution order. Its endpoint is again in W. Starting from W, induction
over requests proves the claim. The decoder is unchanged and does not inspect
the selected policy. No history field is needed to interpret the endpoint. QED.

This is local instantaneous optimality within E, not optimality over all layouts,
not global amortized optimality, and not a guarantee about the next request's
cost. A locally cheap successor may make a future request expensive. Enlarging W
or optimizing an adversarial sequence is a separate mathematical problem.

**Theorem B (cost-preserving rank lift).** Suppose a cost depends only on source
and destination slot positions, operation type, fixed object sizes/alignment and
other explicitly supplied per-position weights, not on the numeric names of
residues. Then the parent common-union rank relabeling preserves E and the cost of
every edge. Consequently the finite cost-minimizing controller lifts to an
arbitrary totally ordered residue universe without new per-block identity bits.

**Proof.** An insertion involves at most three old records plus the new one; a
deletion involves at most four old records. The common union therefore has at
most four distinct residues. Its order-preserving relabeling is a bijection on
the involved exact identities and does not alter slots, surviving-value sources,
transfer edges, vacancy order, object sizes or supplied position weights.
Membership in W is rank-equivariant. Thus it is a cost-preserving bijection on
the allowed successor sets, and preserves their minimum. QED.

Position weights may reflect measured geometry; guessing CPU cycles from them
does not make those weights measured latency. Variable-length keys need their
actual comparison/representation costs and do not automatically fit the u64
residue prototype.

## 3. A concrete failure of minimum-movement ordering

Model a cell as an interval of stride s bytes, with block base offset o within a
declared 64-byte address line. For touched cell indices T, define the full-cell
write envelope

    L_g(T) = union over i in T of address lines intersecting [o+i*s,o+(i+1)*s).

This counts a conservative **address-line envelope**. A source `Option::take`
can write only a discriminant; inactive bytes and padding need not be copied.
The envelope is not actual generated store traffic, RFO requests, cache misses,
HITM events, coherence transfers, or cycles. Reads required for decoding are a
different component. The scalar |L_g| is intentionally a hypothesis to calibrate.

Take s=40, o=0. Exact key labels are `2*residue+home`.

| Item | Parent minimum-movement policy | Alternative safe policy |
|---|---|---|
| Before | `[0,3,2,1]` | `[0,3,2,1]` |
| Request | Delete exact key 0, return its native value | Same |
| After | `[1,3,2,-1]` | `[2,-1,3,1]` |
| Executable survivor transfers | 3→0 | 2→0, then 1→2 |
| Number of survivors moved | 1 | 2 |
| Touched cells, including deletion | {0,3} | {0,1,2} |
| Full-cell address-line envelope | {0,1,2} | {0,1} |

Both endpoints are accepted family members. The second transfer sequence first
fills the deletion hole with exact key 2, then fills the new hole with exact key
3. Exact key 1 remains in cell 3. The alternative preserves every native payload
and returns the same deleted value. The example proves a mismatch between two
declared cost functions; it does not prove that the alternative is faster.

`scripts/check_layout_line_cost.py` independently reconstructs all physical states
and all same-key-set permutations, checks native-source transfer order, and
enumerates all legal safe successors. Current exact receipt:

| Finite object | Count |
|---|---:|
| Normalized representations | 79 |
| Concrete representations | 273 |
| Legal changing state/request pairs | 1,704 |
| All admissible safe successor edges | 2,364 |
| Declared stride/alignment geometries | 80 |

The saved per-geometry totals sum independent state/request observations. They
are not one realizable workload trajectory and must not be reported as cumulative
runtime savings. `orbit-update-line` executes a real evolving request sequence
and pays for candidate evaluation inside the timed operation. It chooses
`(envelope line count, survivor transfers, lexicographic endpoint)`, leaves the
79-state decoder unchanged, and retains all predecessor plan checks. A separate
Rust check exercises all 1,704 finite requests with exact non-Clone tokens.

## 4. Hardware feedback changes the next mathematical question

The existing certificate stores a chosen successor; hardware costs require the
set of permitted successors. The 2,364-edge finite relation is small enough to
retain a per-request Pareto set of source/destination masks, transfer counts and
plan-dependency depths. Costs calibrated on different machines can select from
that relation without changing logical correctness. This is a concrete direction
for compiling the finite proof object into a cheap hardware-sensitive controller.

The current prototype still scans the 79-row family when planning. It has not
implemented a compact direct transition table or a minimax/average-cost policy.
The immediate discriminator is whether reduced line envelopes compensate for
more transfers and cost evaluation. A failure can mean that the scalar envelope
omits instruction/ownership/dependency costs, rather than that the closed family
has no useful extension. Further work should preserve these alternatives instead
of discarding every successor except the fewest-moves one.

The direct decoder control separately converts four symbols (vacancy or rank
0..3) into a base-5 index. The immutable table is 625 bytes, and each entry stores
home bits plus validity. The 316-byte family remains for planning. This is an
ordinary compilation of an existing finite function, not a new data structure;
its role is to distinguish interpretation overhead from representation cost.

## 5. Compatibility boundary with Issue #28

Issue #28 checkpoint `16a49082ccec43d00c354bae1e640487ecfb5a52`,
`research/issue28-marked-layout/theory/identity.md`, Theorem 2b/Corollary 2c,
preserves the moved surviving-identity set under conformal extraction:

    U_h subset U.

Therefore nonnegative source-identity weights or any monotone source-set cost
retain an optimum among request-bearing Graver representatives, assuming stable
classes, the fixed-template/unchanged-box contract and correctly coupled request
markers. A union of fixed **source** cache-line sets is such a monotone cost.

Actual destination-line writes are not a function of U alone. The extracted
realization may change destinations. The #26 envelope controller charges both
source and destination slots; it cannot inherit #28's global optimality corollary
without a new theorem. Shared bucket heads and neighbor links in the #28 index
also write outside the moved data blocks. No native class-only theorem bounds
that total hardware footprint by itself.

**Restricted positive discriminator.** In the q=1 capacity-shrink chain from the
#28 negative control, replace arbitrary identity/destination prices by one common
nonnegative metric d on blocks. An optimal exact endpoint with one surviving
token move exists: move the token at block 0 directly to the empty block n.

**Proof.** Any feasible placement is a directed transfer graph with one net
source 0 and one net sink n; all other vertices have balanced indegree/outdegree.
It contains a path from 0 to n, plus directed cycles. Each moved record pays
d(source,destination). Cycles have nonnegative cost. The triangle inequality
bounds the path cost below by d(0,n). The direct transfer attains that bound,
preserves all exact identities and changes only blocks 0,n. QED.

This elementary metric shortcut does not cover arbitrary pair prices, unequal
record-specific weights, q>1 eligibility, actual cache coherence latency, or
fixed pinned payloads. It is not claimed as a novel general metric theorem. Its
research role is precise: the inherited arbitrary-price obstruction does not
settle structured physical-distance models. Metric validity itself must be
tested before using this positive discriminator to model hardware.

## 6. Scientific status and attribution

Closed safety games, rank lifting, table compilation, lexicographic selection,
Pareto order and metric shortcutting are established tools. The contributions
here are their precise application to the retained 79-state family, the complete
safe-edge hardware-cost counterexample, a cost-preserving lift statement and a
directly executable policy variant. No worldwide priority or general engine
breakthrough is asserted. Concurrent intermediate observations, publication,
TTL, callback panic staging, durability and recovery remain distinct gates.
