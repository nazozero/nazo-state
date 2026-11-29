# Query observations, common update witnesses, and capacity ambiguity

**Direction correction.** The user has prioritized minimum necessary work and
actual performance over originality. This note records a completed scoped
reasoning result; it imposes no new framework, solver, controller or proof gate on
the implementation. Fixed-identity/stable-address assumptions below are optional
contracts and must not be inferred merely from native non-Clone values. Existing
inline Swiss structures remain admissible and should be preferred whenever they
meet the actual semantics at lower measured cost. See `SEMANTICS_AND_COST.md`.

This note generalizes the fifth-round observation-indistinguishability check
from single required answers to **relations of permissible physical updates**.
The result is an exact design criterion and a source of new finite counterexamples.
It does not claim to invent relation factorization, Hall's theorem, decision trees,
or information-theoretic counting, and it is not a cycle lower bound.

## 1. The relevant object is a common witness, not a common answer

Let `S` be the permitted physical states. An operation has input `a` (including
any full key/hash actually computed for that operation). `O_a(s)` is the
observation available before following additional addresses. This may be an
adaptive transcript: every load address and value already obtained is included.
The observation fiber is `F_x={s:O_a(s)=x}`.

For each state, `W_a(s)` is the set of legal completed-operation witnesses. A
witness fixes the action being selected: for example, exact owner identities and
their destination slots. Its definition must include representation validity,
capacity, no loss/duplication, lifetime constraints, and any required outputs.
Later observations must be modeled as later stages of a decision tree; they
cannot be hidden inside a purported observation-free witness.

**Theorem R1 (common-witness criterion).** A deterministic controller that uses
only `x` can select a legal witness for every state in every nonempty fiber if
and only if

`intersection_(s in F_x) W_a(s) != empty`

for every such fiber.

**Proof.** A deterministic controller gives the same witness in every state of
one fiber, so that witness must belong to every corresponding legal set. This
proves necessity. Conversely choose one member of each nonempty intersection;
the resulting controller is legal in every admitted state. This proves
existence, not a cheap computation or a small lookup table. QED.

For finite or countable discrete witness choices, a randomized controller
required to be correct with probability one has the same condition on the
positive-probability support of every selected distribution. A positive-mass
invalid witness fails in its corresponding world. No claim about uncountable
continuous distributions is made. Random choices do not justify a physically
invalid move in this discrete physical model.

For a singleton required answer, this reduces to the usual indistinguishability
test. Repairs are often many-valued, which creates the next obstruction.

## 2. Pairwise checks can miss an arbitrarily high-order obstruction

For `r>=3`, let possible destinations be `{0,...,r-1}`. Admit hidden states
`s_0,...,s_(r-1)` with the same observation, where

`W(s_i) = {0,...,r-1} minus {i}`.

Every collection of at most `r-1` worlds has a common legal destination: choose
an index omitted from that collection. All `r` worlds have no common
destination. Thus even complete pairwise compatibility checks can pass while
the observation-only controller is impossible. The minimal obstruction order
is unbounded as the number of permitted destinations grows.

For `r=3`, the legal sets `{0,1}`, `{1,2}`, `{0,2}` exhibit the smallest such
case. Each hidden state individually has two legal moves; no fixed move is
universally legal. This is stronger than finding a pair with different unique
answers, but it remains an information obstruction for the declared interface.

## 3. Robust Hall theorem for fixed-identity endpoint repairs

Fix owner identities `U`, physical regions `R`, and region capacities `c_j`.
For each hidden state `s` in a fiber, owner `u` may end in any region
`E_s(u)`. A witness is a **single endpoint assignment** `f:U -> R`; within-region
slot assignments can be fixed independently when slots have identical rules.
Do not read this as permission to use a state-dependent execution sequence
without observing that state.

Define robust eligibility

`E_rob(u) = intersection_(s in F_x) E_s(u)`.

Assume eligibility and region capacity are the only constraints on endpoint
assignments; additional coupled constraints between owners are outside this
matching model.

**Theorem R2.** Under those assumptions, a common endpoint assignment exists if and only if the
capacity-expanded bipartite graph with eligibility `E_rob` has a matching
covering all identities. Equivalently, for every `T subseteq U`,

`|T| <= sum_(j in union_(u in T) E_rob(u)) c_j`.

**Proof.** A fixed endpoint `f` is valid in every state precisely when
`f(u)` lies in every `E_s(u)`, hence in their intersection, and capacities hold.
Expanding each region into its `c_j` identical slots then gives ordinary Hall's
condition. QED.

The result needs no independence of the hidden states: all correlations are
retained by taking the actual fiber intersection. If vacancies, slot identities,
or capacities also vary invisibly, they must first be included in the witness
model; the fixed-capacity statement cannot be used without that premise.

This also separates two questions that were previously easy to conflate:

- Every hidden physical state may individually admit a repair.
- One repair may be discoverable from the common observation without refinement.

Only the second is governed by the robust graph. In the three-state example,
every world's graph has many edges while their intersection has none.

## 4. A sharp abstract extra-observation budget

For a finite nonempty fiber `F` in which every state has at least one legal
witness, put `V_p={s in F:p in W(s)}` for every possible witness
`p`. Suppose an ideal state-aware observer may transmit one extra symbol, after
which the controller selects its witness. Let `tau` be the minimum number of
sets `V_p` whose union covers `F`.

**Theorem R3.** The minimum number of distinguishable extra symbols is exactly
`tau`; a fixed-width binary message therefore needs `ceil(log2(tau))` bits.

**Proof.** Each message chooses one witness, so states receiving that message
must lie inside its `V_p`; the selected witnesses must cover `F`. Conversely a
minimum cover gives a message for each chosen witness; assign each state any
message whose witness is legal there. QED.

This is not a free physical encoder. Extracting the message may require node
loads, an index, arithmetic, or an allocation constraint. The theorem measures
the number of required distinctions, not the work of discovering them.

In the high-order `r`-state example, any two distinct witnesses cover every
world, so a single extra bit is sufficient in this ideal model even though the
unrefined impossibility required all `r` states. Obstruction order and required
message size are different quantities.

## 5. Capacity evolution with set-valued query covers

The same criterion allows intentionally ambiguous routes. If a new query for
hidden route `y` is permitted to inspect region set `C_y`, a fixed native
destination is safe without observing `y` only if it lies in

`intersection_(y still possible) C_y`.

With multiple records and capacity bounds this is exactly the robust Hall
problem. Adding common anchor capacity can make that intersection useful, but
the anchor is then part of every relevant query cover. Merely declaring a new
logical capacity does not add usable robust destinations to disjoint leaf
regions.

For a particularly explicit trade, suppose there are `N=2^d` possible route
classes, each query inspects exactly its one corresponding new leaf, and a
candidate support copy may be stored in at most `B` leaves. Full native values
need not be cloned, but references must remain safe and exact ownership must
be preserved separately. A witness's `B` copies serve at most `B` route worlds.

**Theorem R4 (route ambiguity/support budget).** In that single-leaf model with
integer `B>=1`,
`tau=ceil(N/B)` ideal extra symbols are necessary and sufficient. With `t`
additional observation bits, necessarily `2^t B >= N`.

**Proof.** Each witness covers at most `B` worlds, so fewer than `ceil(N/B)`
witnesses cannot cover all `N`. Partition the routes into groups of at most
`B`, duplicate candidate support into each group's leaves, and let the extra
symbol select the group; this meets the lower bound. QED.

At zero new information, a resident with `d` unknown independent route bits
needs support in all `2^d` leaves. A common ancestor region or an additional
indirection evades the single-leaf premise, but adds exactly that region or
dependency to the query contract. A native observation may reveal all remaining
route bits at once and remove the duplication obligation; its real read cost
must be charged. These alternatives cannot be collapsed into a claim of
information-free growth.

## 6. Construction suggested by the criterion

The address-color construction in `ADDRESS_OBSERVATION.md` changes the admitted
fiber rather than calculating a more expensive answer from unchanged data.
The owner pointer is already obtained for migration. Allocation constrains its
address color to the required future hash class, so states with different
future child bits no longer have the same permitted pointer observation.
Robust eligibility for that split becomes a singleton correct child; the
separate native-hash read can disappear.

The paid changes are narrower available native slots, class-specific allocation
state and potentially retained/slack memory. Existing exact equality and query
fingerprint paths remain. This is a constructive application of R1/R2, not a
general statement that all physically encoded metadata is fast.

## 7. Verification contract

`observation_oracle.rs` independently enumerates small hidden-world eligibility
systems, compares common endpoint assignments with a solver on intersection
eligibility, verifies Hall subsets, checks all proper-subset high-order
examples, and validates the support/message budget with an independent set-cover
solver on small route universes. It also checks address bit extraction and
history-sensitive slab growth against independent population formulas.

Finite exhaustive agreement supports the implementations of these statements.
The parameterized proofs establish their full stated ranges. Neither validates
the main map's unsafe ownership code, concurrent memory model, hash quality, or
hardware speed.
