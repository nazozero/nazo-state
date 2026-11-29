# Independent proof review: immutable two-coordinate event certificates

This is an independent mathematical attack/review of the third representation
proposed in Issue #29. It does not claim that two-coordinate clocks, coordinate
maximum, or adaptive two-chain covers are new. Source attribution and priority
assessment are separate. No additional exhaustive matrix was run for this
review; its evidence is the induction below and explicit boundary examples.

## 1. Exact domain, identities, and update

Use event IDs `1,...,n`; coordinate zero means no event. An event has an
immutable stamp `s(e) in {0,...,e}^2` with `max(s(e))=e`. The current state
keeps two latest permanently coloured IDs `L=(L0,L1)` and `f=max(L)`.
The tail `(f,n]` consists of singleton components and is provisionally
unassigned for certificate purposes.

The input to an insertion consists of old parent **event handles/stamps from
this same valid generated history**, not arbitrary pairs of integers. Let
`D` be their coordinatewise maximum, or `(0,0)` for no parents. Put
`below_i := D_i >= L_i`, interpreting zero maxima as vacuously covered.

- If both flags are false, reject the width-three extension before mutation.
- If both are true and either `n=f` or `D=(n,n)`, create the universal stamp
  `s(n+1)=(n+1,n+1)` and leave `L` unchanged.
- If both are true otherwise, create `s(n+1)=(D0,n+1)` and set
  `L=(n,n+1)`.
- If exactly side `i` is false, that side is touched. If `n>f`, first set
  `L_i=n`. Put `j=1-i`, set `L_j=n+1`, and create `s(n+1)` by replacing
  coordinate `j` of `D` with `n+1`.

Generated certificates are the closure of `(0,0)` and the valid event stamps
under finite coordinatewise maximum and minimum. This generation/provenance
condition matters. The interpretation is

`I(C) = { e : s(e)_0 <= C_0 and s(e)_1 <= C_1 }`.

## 2. Strong invariant needed for the proof

The virtual fixed-orientation chain construction from `RESULTS.md` is a proof
device. The implementation does not need to store its colours. At every prefix:

1. Every event `e<=f` has a permanent colour `gamma(e)`. Its colour class is
   a chain, and `s(e)_[gamma(e)]=e`.
2. Every tail event `f<e<=n` has diagonal stamp `(e,e)` and is above all
   earlier events.
3. Every generated certificate `C` has coordinates at most `n`, and either
   `max(C)<=f` or `C` is diagonal.
4. For every finalized event and **every generated certificate**,

   `s(e)<=C  iff  e<=C_[gamma(e)]`.

5. Event-stamp dominance is exactly the actual dependency order, including
   reflexivity. Existing event stamps never change.

Property 4 is stronger than merely saying that a stamp's own coordinate is its
event ID. Without it, a large own-coordinate threshold could still fail to
cover the event's other coordinate. It is the key obligation behind the
constant-size top tests and exact union operation.

## 3. Why generated max/min operations preserve the invariant

Fix permanent colours. If Property 4 holds for certificates `A,B`, it holds
for their maximum: when the event's own coordinate in `max(A,B)` reaches its
ID, that coordinate reaches it in at least one operand, which therefore
dominates the full event stamp. The reverse implication follows from the
event's own stamp coordinate equalling its ID. For minimum, the own threshold
reaches the ID in both operands, so both dominate the full stamp; conversely
full dominance of the minimum implies both own thresholds.

Property 3 is also closed under max/min. Two pairs bounded by `f` remain so.
A diagonal pair above `f` dominates every bounded pair; combining them gives
one of the two. Two diagonal pairs again give a diagonal pair.

Thus it suffices after each insertion to prove these properties for all old
generated certificates and the one new principal stamp, then take their
lattice closure. It is not necessary to enumerate or rewrite that closure.

## 4. Insertion proof and the formerly ambiguous diagonal events

Assume the invariant for the old prefix. The parent union is exact by the
max rule proved in Section 5 below. If a parent is in the live tail, its
diagonal stamp dominates every earlier selected parent; otherwise all parent
stamps have coordinates bounded by `f`. Consequently a predecessor ideal
that touches the tail is a chronological prefix. For the finalized vertices,
Property 4 means the two `below` flags test the actual two incomparable
component maxima, so the width rejection and case selection are complete.

### Universal insertion

All old events are predecessors exactly in the stated case: both finalized
maxima are covered, and either no tail exists or its last diagonal stamp is
covered. Every old event stamp has coordinates at most `n`, so the new
diagonal `(n+1,n+1)` dominates all of them. Conversely no old certificate can
contain the new event. The new event extends the singleton tail, all permanent
colours remain fixed, and Properties 1–5 continue to hold.

### Partial tail, with both finalized maxima included

Here the old tail is nonempty and its last event is excluded. The virtual
construction colours the whole old tail zero and the new event one.
The new stamp is `(D0,n+1)`.

For an old tail event `e`, its unchanged stamp is `(e,e)`. Before insertion,
it belongs to the predecessor ideal precisely when it is below both coordinates
of `D`. If `D` is bounded by `f`, no such tail event belongs; if it is a live
diagonal, membership is exactly `e<=D0`. The new stamp has exactly that same
membership test for the old tail.

Among old finalized colour-zero events, coordinate zero is unchanged, so
membership is unchanged by Property 4. All colour-one finalized events were
already predecessors because their latest maximum was included; increasing
coordinate one introduces no unintended old vertex. The new stamp therefore
represents exactly the predecessor ideal plus the new event.

### Exactly one finalized maximum missing

Let the touched colour be `i` and the new event's colour `j=1-i`. Here `D`
must be bounded by `f`; a live diagonal would include both finalized maxima.
The whole old tail is excluded and is virtually assigned colour `i`. The
new stamp keeps `D_i` and replaces coordinate `j` by `n+1`.

Every old tail event has diagonal `(e,e)` with `e>f>=D_i`, so it remains
excluded. Old colour-`i` membership is unchanged by Property 4. All old
colour-`j` events were already included, so raising that coordinate only adds
the new event. Again the birth stamp is its exact principal ideal.

### Why binding the tail needs no stamp rewrites

Consider any old generated certificate `C` and a newly finalized tail event
`e`, whose unchanged stamp is `(e,e)`. If `max(C)<=old_f`, neither its own
threshold nor its full stamp is covered. Otherwise `C` is diagonal, in which
case full-stamp coverage is exactly coverage of either chosen own coordinate.
Thus Property 4 survives either permanent colour choice. The new event has
fresh ID `n+1`, so old certificates cover neither its own threshold nor its
stamp. The preceding case proofs establish Property 4 for the new birth
certificate. Section 3 then extends it to every new generated certificate.

The two new virtual component maxima remain incomparable, exactly as in the
fixed-orientation construction. Their IDs update `L` by the stated rules.
After a nonuniversal insertion `f=n+1`, so the bound part of Property 3 is
immediate for all existing stamps. This completes the induction.

## 5. Exact operations and the noncanonical quotient

The birth proof establishes `s(e)<=s(x)` exactly when `e` is an ancestor of
`x`. Every represented set `I(C)` is therefore an ideal.

For finalized events, Property 4 turns union and intersection into OR and AND
of one coordinate's threshold. For live-tail events, Property 3 says every
certificate either misses the whole tail or is a diagonal prefix; their union
and intersection are maximum/minimum of prefix endpoints. Hence, for generated
certificates,

`I(max(A,B)) = I(A) union I(B)` and
`I(min(A,B)) = I(A) intersect I(B)`.

Every actual ideal is represented: take the maximum of the principal stamps
of its maximal elements, or zero for the empty ideal. In width two there are
at most two maximal elements, although discovering them is a separate task.

This map is a surjective lattice homomorphism, **not necessarily injective**.
For incomparable `a,b` with stamps `(1,1)` and `(0,2)`, their meet `(0,1)` and
the pair `(0,0)` both denote the empty ideal. Raw vector equality is not exact
semantic equality. Coordinatewise certificate comparison is sufficient for
ideal inclusion but its converse can fail. No constant-time semantic
equality/subset, enumeration, or maximal-element extraction is proved here.

## 6. Essential negative controls

**Arbitrary raw updates are unsound.** After `a=(1,1), b=(0,2)`, the state is
`L=(1,2)`. An arbitrary pair `D=(1,0)` denotes the empty ideal under dominance,
but the top flags are `(true,false)`. The update rules would accept a new
stamp `(3,0)`, although it is incomparable with both old event stamps and
the resulting poset has width three. The raw pair is not generated from this
history by the allowed operations. Do not accept unvalidated foreign pairs
as principal-parent certificates.

**Maximum of arbitrary pairs can produce a ghost.** With `a=(1,1)`, the raw
pairs `(1,0)` and `(0,1)` each exclude `a`, but their maximum includes it.
The exact-union theorem applies to the generated domain, not all of `N^2`.
Minimum gives intersection of dominance regions even for raw pairs, but that
alone does not repair raw-union or insertion behavior.

The no-late-old-edge, stable-identity and width-two restrictions from
`FROZEN_CUTS_REVIEW.md` remain essential. The proof does not supply a
multiwriter memory-ordering or atomic-commit protocol.

## 7. Costs and valid-log recovery

With direct access to the already generated parent stamps, computing `D`
costs `O(d)` coordinate maxima for `d` parents. Classification and creating
the new two-word stamp use `O(1)` further logical operations and a constant
number of state writes. No old stamp, event-colour row, run record, or chain
expression is rewritten or searched. Membership uses two comparisons when
the event stamp and certificate are provided; fetching a stamp by a handle
is separately a normal array/index access. Union and meet use two maxima or
minima. A Vec append may still relocate its allocation, so these bounds are
logical word operations, with allocation separately amortized or reserved.

The operational frontier can be reconstructed from a **complete accepted
generation prefix** of a valid append-only stamp log without storing historical
colours. Every ID `1,...,n` must be present in the control history, or an
equivalent validated generator checkpoint must be supplied. Replay IDs in order:

- If `s(e)=(e,e)`, leave `L` unchanged.
- Otherwise exactly one coordinate equals `e`; call it `j`. Set `n=e-1`
  and `f=max(L)` from the previous prefix. If `n>f`, set `L_[1-j]=n`; then
  set `L_j=e`.

Every nonuniversal rule finalizes the old tail in the opposite colour and
the new event in its unique fresh-coordinate colour, which proves this
replay rule by induction. This is reconstruction from a trusted complete prefix,
not verification that serialized pairs came from the declared parent edges.
Auditing those edges requires their separate evidence; crash publication
requires complete durable event effects and certificate records. A checkpoint
can retain `n,L` to avoid replaying the entire history, with normal checkpoint
publication and retention obligations.

**A recoverable ideal need not be a complete generation prefix.** For example,
`a=(1,1)` and independent `b=(0,2)` may have only `b`'s effect durable. The set
`{b}` is a valid ideal, but its one record cannot be treated as the complete
two-event control prefix. If a restart keeps high-water ID `n=2` but defaults
`L=(0,0)`, a new event `c` with no parents receives `(0,3)`, falsely making
`b=(0,2)` an ancestor. If instead the old `L=(1,2)` is preserved, the original
full generator history is correctly restored, but an event independent of
both historical events is rejected as width three. Continuing the survivor-only
history with `a` removed requires a new sparse-ideal continuation theorem;
simply retaining stamps for surviving effects does not prove it.

There is also a direct ambiguity in the missing control state. Keep only
durable event `a=(1,1)` and accepted-ID high-water mark `2`. The lost second
event might have been universal, with stamp `(2,2)` and generator state
`L=(0,0)`, or independent, with stamp `(0,2)` and state `L=(1,2)`. In both
histories `{a}` is a valid durable ideal, and the retained record plus high
water are identical. Thus those surviving data alone do not identify the
original generator controls. This is a control-recovery information issue,
not a counterexample to historical membership decoding for retained stamps.

Complete generation metadata and dependency-closed durable effects are
different obligations. A checkpoint/log may preserve the former while the
latter is a non-prefix ideal, but this review does not supply the crash protocol,
publication order, missing-event treatment, or a proof that the two can be
retired independently. The two-word causal stamp does not include payload
effects, WAL framing, checksums, allocator high-water state or crash evidence.

## 8. Exact implicit predecessor heads from a complete prefix

There is a useful mathematical reconstruction result, still under the complete
valid-prefix premise. Each nonzero coordinate `s(e)_i=k` of a principal event
stamp names an actual ancestor event `k`, and `s(k)_i=k`. The proof is induction:
a fresh coordinate is the new event itself; an inherited maximum comes from
some parent, whose corresponding coordinate has the property already. This
lemma applies to principal stamps and parent unions, not arbitrary meets.

For a nonuniversal new event `x`, let `j` be its fresh-coordinate colour and
`i=1-j`. Let `A` be the old `L_j` and `B=s(x)_i`, omitting zero IDs. Both heads
belong to the true predecessor ideal: the old maximum in colour `j` was
included, and `B` is an inherited-coordinate ancestor. Their principal ideals
cover the entire predecessor ideal:

- Every old finalized colour-`j` predecessor is below its chain maximum `A`.
- Every old finalized colour-`i` predecessor has ID at most `B`. Since the
  principal stamp of event `B` has coordinate `i` exactly `B`, Property 4
  puts that predecessor below `B`.
- If any live-tail predecessor exists, the predecessor ideal is the diagonal
  prefix ending at `B`, and that universal tail event covers them all.

For a universal new event, the old tail's last event `n`, if present, covers
all old events. Without a tail, the two old finalized maxima cover the two
chains. Omit zeros at the empty beginning.

Thus at most two heads can be reconstructed from each valid new stamp and
the immediately preceding generator controls, with exactly the same transitive
predecessor ideal as the original declared parents. The heads need not be a
minimal antichain. This is a representation/replay theorem, not permission
to discard the controls needed to reconstruct them, nor a proof of sparse
crash continuation or real effect durability.

### Focused finite acceptance

`verify_implicit_recovery_heads.py` builds event stamps from the independent
graph-based fixed-orientation colouring, not from the pair-clock conditional
implementation. It checks only these new head/provenance/replay obligations
against explicit predecessor masks. The compact receipt is
`implicit-recovery-verification.json`: all 3,217 width-two extensions through
seven events passed, including zero-, one- and two-head cases. Both missing-
control negative examples above are retained. This check preserves transitive
dependency closure, not the identity or multiplicity of the originally
declared immediate parent list. It is not a physical crash test or a repeated
membership/ideal-composition matrix.

## 9. Independent Rust source review

Reviewed `../pair_clock.rs` at SHA-256
`b3b5538df1f530165cd294bf6365b39a72d5fca3868f89c351f8527f6432f633`.
No source edits or extra exhaustive test matrix were made by this reviewer.

The implemented `Clock::insert` accepts zero-based handles into its own
retained `events` vector, while stored stamp coordinates are one-based IDs.
This enforces the same-history principal-stamp input domain; the raw-pair
negative example above cannot enter through this method. Unknown handles and
the width-three case return before any clock mutation. The three accepted
transition branches, the touched-side selection, and the delayed-tail binding
match the proved rules. Event stamps are appended once and existing stamps
are never assigned to again. Generated union/intersection and event membership
use exactly the two coordinate operations described above.

The finite CLI checks old principal ideals and their pairwise union/meet.
The Rust test for noncanonical empty ideals correctly warns that invoking the
event-membership comparison on a general certificate is not an exact semantic
subset test. Its deliberately direct `Stamp` constructions are test controls,
not an authorized input path for production dependency updates.

The `control_words=2` counter counts only the two additional `latest` words.
The event count comes from the ordinary Vec length field; its pointer, length
and capacity form additional fixed container metadata. Logical stamp counts
exclude allocator relocation, as required by the separate allocation caveat.
No proof of allocation-panic staging, weak-memory publication, atomic payload
effects, or physical crash recovery follows from this sequential source.
