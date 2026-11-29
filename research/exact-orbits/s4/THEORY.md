# One charged selector bit closes a four-residue, four-slot family

Issue #26; fixed parent `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Date: 2026-11-29. This is a new finite construction for this research project,
with a complete independently checked certificate. It is not a claim of world
priority, an unrestricted zero-metadata solution, or an engine performance gain.

## 1. Exact model and the model change

There are four fixed physical slots and eight exact keys `(q,h)`, where
`q in {0,1,2,3}` and `h in {0,1}`. Each occupied slot stores only its unchanged
residue `q` and an opaque native payload `V`. A physical state also stores one
explicit selector bit `c`. Empty slots have one abstract canonical empty state.
The selector is the only additional dynamic metadata in this construction.
Fixed decoder masks and a fixed membership table are shared program data and
are charged separately below.

Every exact keyset of size at most four is supported, including both homes of
the same residue, with unequal payloads. A request may insert a new key below
capacity, replace an existing value, get a borrowed value, or delete any key.
Each insertion/deletion moves at most one **surviving exact identity** to another
physical slot and changes the selector at most once. Placement of the new record
and removal of the deleted record are not survivor movements. A value remains
associated with the same complete `(q,h)` identity throughout an update.

The model is sequential, with atomic completed-operation observations. This
does not make intermediate writes decodable to concurrent readers and does not
establish crash atomicity or stable addresses for inline `V` across mutation.
No home bit is hidden in payloads, stale empty bytes, allocation order, or a
mutable policy table. Queries and replacement are representation self-loops.

The inherited zero-metadata model is described in [#16 FINITE_MODEL.md](https://github.com/nazozero/nazo-state/blob/01e9e2854fe21bc0289307db580907ab8b51921b/research/round2-math-foundations/FINITE_MODEL.md).
Adding the selector is an explicit model change, not a solution of that model.

## 2. The decoder

For each residue, the home-0 slots are given below. Home 1 uses the complementary
two slots. The exact home at a slot is therefore local once `c` is read.

| Residue | Home-0 slots at `c=0` | Home-0 slots at `c=1` |
|---:|---|---|
| 0 | `{0,1}` | `{0,1}` |
| 1 | `{0,2}` | `{0,2}` |
| 2 | `{0,3}` | `{1,2}` |
| 3 | `{0,1}` | `{0,1}` |

In four-bit mask notation these are `M0=(3,5,9,3)` and `M1=(3,5,6,3)`.
Residues 0 and 3 deliberately share a slot partition. Only residue 2 changes
its interpretation when the selector flips. A key query reads the selector,
examines at most the two permitted slots, and compares the exact residue.
Its opposite-home counterpart has disjoint permitted slots, so repeated
residues do not cause false membership or a swapped payload association.

### Selector-change movement lemma

For arbitrary two local decoder slices, every surviving exact record whose
current slot has the wrong decoded home in the new slice must relocate during
a selector change. If its two allowed slot sets are disjoint, this obligation
holds regardless of its current permitted slot.

Proof: keeping that record in its old position would make the new selector
decode it as another home, while the record's exact identity and opaque value
must be preserved. Different surviving identities require different charged
relocations. Summing those obligations gives the lower bound.

For the displayed construction, every surviving residue-2 record must move on
a selector flip. Consequently a flip is impossible at the one-move budget
when both residue-2 identities survive; with one such survivor, that record
must be the moved survivor. With none, the selector can flip without a
home-induced movement. These are necessary conditions, not a sufficient
standalone strategy. The full safety certificate enforces them automatically.

## 3. The finite closed-family theorem

**Theorem.** The displayed decoder admits a family of 782 complete physical
states containing empty and closed under every legal request. Each insertion
or deletion needs at most one surviving-record movement and one selector-bit
write. Every keyset of size at most four is reachable from empty under a
winning policy. In the admitted physical state space of this fixed decoder,
this family is the greatest winning family.

### Complete certificate and proof structure

A physical state is `(c,[k0,k1,k2,k3])` with `k=2q+h` as a **proof label**, and
`-1` for empty. The implementation never stores this full proof label. Retain
only arrays with distinct nonempty exact labels whose homes agree with the
decoder. There are exactly 862 such complete physical states, 431 per selector.

For a state and a legal request, enumerate every state with the requested
resulting exact keyset and at most one surviving identity at a different slot.
Either successor selector is allowed. This definition includes all possible
endpoint choices, not only the successors selected by a policy. At a completed
sequential operation, each such endpoint is executable: delete first if needed,
move the one changed survivor to a newly available hole, then place the new
record if needed. No unmoved survivor can occupy its destination.

Starting with all 862 admitted states, safety elimination removes 64 states at
rank 1 and 16 at rank 2. The remaining 782 states each have a successor in the
same family for every request. The certificate retains all 5,184 choices for
membership-changing state/request pairs. Queries, present-key replacement,
and absent deletion are self-loops with their exact return behavior.

For a removed state the certificate gives one spoiling request. The independent
checker reconstructs **all** eligible successors and verifies that every one
has strictly smaller removal rank. Thus no removed state can support every
future sequence. For a retained state it checks each selected successor's
exact logical effect, survivor movement, decoder agreement and retained rank.
Induction gives closure for arbitrarily long operation sequences. This proves
both the positive and greatest-family statements in this finite model.

Initialization is `(c=0, all empty)`, a retained state. To realize any chosen
logical keyset, insert its distinct keys in any chosen order and follow the
certified successor policy. Each intermediate occupancy is at most four, so
closure supplies the complete path. The independent policy reachability check
visits 458 complete states and covers all `sum(C(8,k),k=0..4)=163` logical sets.
There is no assumption that every retained state is reached by that particular
deterministic policy, and no canonical-layout restriction on the family.

Recovering an already saved valid completed state needs its four literal slots
and selector, followed by decoder/membership validation. This does not provide
a crash protocol or a way to repair an arbitrary invalid physical state.

### Certificate identities and independent checking

- `selector-certificate.json`: complete 862-state witness, SHA-256
  `1868138f2d463fdfff53ba016947341a55e43fba28ed4b4007b6b05f916b7a7b`.
- `selector_certificate.py`: deterministic certificate generator.
- `../games/check_selector_lift.py`: independently reconstructs states from
  visible selector/residue words, reconstructs endpoints by exact keysets and
  survivor positions, checks this certificate, and compares all ranks with a
  fresh Rust safety-kernel execution.
- `../games/selector-verification.json`: the independent accepted receipt.

The generation code temporarily quotients away selector multiplicity because
endpoint movement depends only on the exact slot arrays and the new selector
can be chosen freely once per operation. It obtains 697 projected arrays and
641 winning projected arrays. Those are **not** complete physical-state counts.
The independent checker uses the 862/782 complete states and proves that all
selector lifts of a projected array have the same safety rank.

This is finite certificate verification, not a Lean-kernel formalization.

## 4. Exact one-bit threshold within the local decoder class

With zero selector states beyond a fixed decoder, a record-local home decoder
cannot support full four-slot capacity for four distinct residues, even with
unrestricted record movement. Fix any physical slot `v`. For each residue the
two homes' allowed slot sets are disjoint, so at least one home excludes `v`.
Choose that home for each of the four distinct residues. All four exact records
would have to fit in the other three slots, a contradiction.

This is the inherited [K4 local-decoder obstruction](https://github.com/nazozero/nazo-state/blob/5fc11dd75f7d51daad150d85bee7c238cb87e671/research/data-layout/theory/FINITE_K4.md),
not a newly invented lower-bound argument. Combined with the explicit positive
above, it gives a new exact finite threshold for this project: **one selector
bit is necessary and sufficient in the four-slot/four-residue record-local
decoder class at survivor movement budget one**. This statement does not rule
out a zero-bit **contextual** decoder. It also does not decide which one-bit
models could succeed with zero survivor movements.

Nor does this finite one-bit construction extend automatically to an arbitrary
residue universe. The parent task's selector-capacity theorem distinguishes
finite numeric exceptions from arbitrary-universe local decoders. A scalable
contextual representation may use information from other records or holes;
that changes the premises of the local-decoder bound.

## 5. Static coverage is sharply insufficient even within this small family

Freeze slice 0 as above and enumerate all `6^4=1,296` balanced second slices.
Only two choices have a winning initial empty state:

1. `(3,5,6,3)`, the displayed choice, which flips residue 2;
2. `(3,10,9,3)`, which flips residue 1.

There are 408 choices covering all 70 full four-key sets statically. Of those,
406 still lose the complete safety game. These numbers describe this bounded
family with its fixed first slice; they do not count all possible decoders.
`search_selector.py` and `selector-results.json` retain the experiment.

A discriminating control flips residue 3 instead: `M1=(3,5,9,12)`. It covers all
70 full keysets but has **no winning physical state**. The 862 complete states
are removed in layers

`80, 8, 40, 138, 176, 240, 120, 60`.

`selector-negative-certificate.json` supplies every state rank and a spoiling
request. The independent checker verifies all possible endpoints; the receipt
is `../games/selector-negative-verification.json`. The certificate SHA-256 is
`50fc1283f26c8e3431efd13ee18a2045e8dc0a92ebafb6c39926bfaa27c6415f`.
Its selector-erased projection has 699 exact arrays, all losing. The negative
result is for this fixed decoder, despite its complete static coverage.

This comparison isolates a dynamic fact: choosing where the selector acts is
not merely a matter of fitting more logical states. The affected identities
must admit compatible future insertions and deletions under the movement cap.

## 6. Removing graph search from the finite runtime

The certificate's 5,184 successor entries are not stored in every region or
used as a runtime transition table. The standalone safe Rust prototype
`selector_region.rs` instead stores:

- four `Option<Record<V>>`, where `Record` contains only residue and `V`;
- one `bool` selector;
- one shared immutable `[u64;20]` membership mask, **160 actual bytes**.

For a candidate visible arrangement, form the index
`c*625 + sum(digit(slot)*5^slot)`, where residue digits are 0 through 3 and empty
is 4. A mask bit tests winning membership. Before using that bit, the controller
checks that every surviving proof identity's home still agrees with the new
selector/slot. The mask alone must never authorize reinterpreting a payload.

To insert with `n` old records and `h=4-n` holes, enumerate the `h` placements
with no survivor move, then choose one old survivor, one old hole as its new
slot, and one of the `h` resulting holes for the new record. This gives exactly
`h+n*h^2` distinct endpoint candidates before decoder rejection. For
`n=0,1,2,3`, the counts are `4,12,10,4`, so trying both selectors needs at most
24 candidate tests. Each test examines at most four tiny proof labels and one
fixed membership bit; no generic graph traversal or SAT call occurs at runtime.

For deletion from occupancy `n`, there are
`1+(n-1)*(5-n)` endpoint candidates, at most five; both selectors need at most
ten candidate tests. The implemented first-success policy observed maxima 19
for insertion and 8 for deletion over the complete winning family. These are
finite operation counts, not latency measurements or a universal optimality
claim for finding successors.

All planning occurs before payload mutation. Execution uses ownership moves
through `Option::take`, never reads or clones `V`, and returns removed/replaced
values as owned values. Lookup returns `&V` tied to `&self`; mutation requires
`&mut self`. This is a sequential Rust ownership property, not a new concurrent
borrow or reclamation protocol.

### Costs that are not erased by the mathematical one-bit count

The abstract selector carries one bit, but Rust stores the standalone `bool`
in one byte. On the recorded x86_64 target, `Region<u64>` occupies 104 bytes,
including slot representation and alignment. The mask occupies 160 shared
bytes. Occupancy is represented by `Option`, not received for free. Candidate
planning uses transient key-label arrays and control variables. Inline `V`
relocation moves its representation bytes; a boxed payload's backing allocation
can remain at the same address, but boxing has its own cost. None of these
facts establish total-space or performance superiority to explicit home bits.

The prototype checks all 782 winning states and all 18,768 get/put/remove
requests, including 5,184 membership-changing requests. Non-Clone payloads
retain their heap addresses through survivor moves; 44,400 created payloads
are dropped exactly once. Present-key replacement and absent get/remove are
checked, as is returning the input value on a full-region insertion failure.
`selector-region-results.json` records the counts. No timing benchmark is used.

Build and run with the pinned compiler:

```sh
/home/agent/.cargo/bin/rustc --edition=2024 -D warnings -C opt-level=2 \
  research/exact-orbits/s4/selector_region.rs -o /tmp/nazo-issue26-selector-region
/tmp/nazo-issue26-selector-region
```

## 7. What the inherited S4 seed check did and did not settle

The original [S4/V4 full-and-face construction](https://github.com/nazozero/nazo-state/blob/01e9e2854fe21bc0289307db580907ab8b51921b/research/round2-math-foundations/PERMUTATION_RELAXATION.md)
has 16 selected full states and 32 selected three-record faces. A separate
check retained all 3,393 concrete exact arrays, removed only decoder conflicts
with those 48 seeds, and temporarily allowed nonseed conflicting decodings
simultaneously. After the 464 seed conflicts are removed, all 2,929 remaining
arrays survive the safety overapproximation, including all 48 seeds.

This is **inconclusive for exact seed extension**. It proves neither an exact
decoder nor the existence of a full representation family. It also proves no
impossibility. The failed elimination route is retained in `check_seed.py` and
`seed-results.json` rather than silently discarded or reported as success.

## 8. Reduced zero-selector question remains without an accepted verdict

After the one-bit result, the two-slice union was used as a restricted candidate
space for a contextual decoder with **no physical selector**. Choose a subset
of its 697 exact arrays, allow several representatives per logical set, forbid
conflicting interpretations of any visible array, require empty, and require
full operation closure. The frozen formula has 697 variables and 4,899 clauses,
including 266 visible-conflict exclusions. Its ordered DIMACS SHA-256 is
`9d54f364568c2f1213c21f5d12e61ecce4b400fc90b2ddeaff20daa84eebe0a4`.

One preregistered Z3 invocation, capped internally at 20 seconds and externally
at 40 seconds, replied UNSAT. **No independently checked UNSAT proof was
obtained, so this is not an accepted negative result.** The receipt explicitly
sets `accepted_verdict=null`. This does not settle even the restricted union,
and certainly does not settle unrestricted numeric `(4,4,1)`.

The next concrete action is to recover a small independently checkable proof
for this exact reduced formula, or derive a structural contradiction from its
266 ambiguous visible patterns. Alternatively, seek a contextual family outside
the union. Repeatedly increasing solver time on the old unrestricted formula
would not answer the new structural question by itself.

## 9. Scientific scope

K4 endpoint partitions, safety-game greatest fixed points, permutation encoding
and rewriting-code multiplicity are inherited or established methods. The
project-specific contribution here is the explicit successful two-slice decoder,
its greatest closed family, the exact finite local-selector threshold, the
matching full static-coverage/empty-kernel counterexample, and the compact
controller that realizes the certificate with opaque native values.

The prior bounded source review in [#16 ORIGIN_PRIOR_ART.md](https://github.com/nazozero/nazo-state/blob/01e9e2854fe21bc0289307db580907ab8b51921b/research/round2-math-foundations/ORIGIN_PRIOR_ART.md)
already distinguishes these questions from classical implicit dictionaries and
rank-modulation codes. This work has not conducted an exhaustive priority search
or imported a new external theorem based only on an analogy.
