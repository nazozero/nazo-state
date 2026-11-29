# Conservative expiry evidence under native relocation

Status: doc-only derivation after the C5 source freeze
`a1d8df5bbb353763d6b5a298525d4c63bb06053f`. The direct native-table control
described below is **UNIMPLEMENTED**. This note introduces no new timing,
source modification or global originality claim. The algebra is an elementary
min-semilattice specialization of the certificate-repair criterion; its use
is to specify exactly which work a future physical control may share.

## 1. Concrete groups and their certificates

Let a physical group `g` contain a finite multiset `E_g` of native resident
records. Records have distinct native/logical identities where the engine
requires them; equal deadline values do not collapse two records. Include
expired records until the actual removal transition consumes their ownership.
Logical absence on a TTL-filtered read is not physical removal.

For this transition, let the group's deadline encoding be the fixed monotone
map `phi_g` into `{0,...,M}`, where `M` denotes no finite deadline. C4/C5 use
the documented saturating relative-time encoding with `M=2^63-1`. Native
`Instant` and `Option<Instant>` remain the authority. Define

\[
\mu_g(E)=\min_{x\in E}\phi_g(d_x),\qquad \mu_g(\varnothing)=M.
\]

The stored gate is a conservative lower bound

\[
L_g\leq\mu_g(E_g).
\]

Thus `phi_g(now) < L_g` permits skipping the group: a due finite native
deadline would have encoded value at most `phi_g(now)`, contradicting the
bound. Equality does not permit skipping. Clipping can cause extra scans;
it cannot license declaring a record expired without its native deadline.

The physical group and the encoding are part of the certificate's meaning.
A source group's relative integer is not automatically a destination group's
integer when their anchors differ. Retained groups need an unchanged encoding
or a separately proved, paid certificate conversion. Fresh destination groups
can start at `M` and encode every arrival under their own anchor.

## 2. Incoming-evidence transport law

Let `D_g` be the departing submultiset of `E_g`, and `I_g` the incoming
multiset, with each incoming deadline interpreted by the destination's
`phi_g`. A renewal can be represented by removing the old deadline-labelled
record and inserting its replacement label. Native ownership need not be
duplicated to use this mathematical decomposition.

The successor contents are

\[
E'_g=(E_g\setminus D_g)\uplus I_g.
\]

Maintain the gate by

\[
\boxed{L'_g=\min\bigl(L_g,\mu_g(I_g)\bigr).}
\]

**Transport theorem.** If the old gate is valid, this rule gives a valid
successor gate without reading any surviving deadline or repairing a
departure's contribution.

**Proof.** Every survivor already has encoded deadline at least `L_g`.
Removing other records cannot invalidate that fact. Every incoming record
has encoded deadline at least `mu_g(I_g)`. The minimum of those two bounds
therefore bounds every member of the successor. If either side is empty,
the convention `min(empty)=M` preserves the argument. No statement about
native-reference lifetime or publication atomicity is used to prove this
numerical implication. Those premises must hold independently. ∎

The arrival fold is associative, commutative and idempotent. Arrivals may be
processed one at a time or batched once per destination. A pure departure
leaves the old gate unchanged; an extension of one deadline need not raise
it; a newly earlier deadline lowers it. Across a rehash into fresh groups,
folding all actual arrivals from `M` computes exact encoded group minima.
It does not require a second pass over the resulting owners.

Idempotence concerns a scalar bound only. Processing the same arrival twice
does not change that bound, but it would not justify duplicating the native
record, a durable origin or an ownership token.

## 3. What can be tightened without more observation

Consider a local observation class that supplies `L_g`, the departing
identities and any already read departure fields, and the actual incoming
encoded deadlines. Suppose it supplies no stronger bound for the surviving
records. If this class admits a state with at least one survivor whose
encoded deadline is exactly `L_g`, then

\[
\min\bigl(L_g,\mu_g(I_g)\bigr)
\]

is the **largest universally sound scalar lower bound** obtainable from
those observations alone. In that admitted state the true successor minimum
equals this expression, so any greater proposed lower bound is false.
This is an indistinguishability argument, not a claim that every physical
encoding or every richer metadata state admits that witness. If `L_g` is not
an admissible survivor encoding, or additional observations restrict the
survivors, the best bound can be stronger. The general intersection rule in
`CERTIFICATE_REPAIR.md` handles those cases.

There are exact exceptions with useful implementation meaning:

- If the survivors are known empty, set `L'_g=mu_g(I_g)`; retaining the old
  gate would be needless conservatism. If the whole successor is empty, its
  exact gate is `M`.
- If the successor's only resident deadline is already known, its encoding
  is an exact gate. More generally, any already available exact successor
  minimum can replace a weaker lower bound.

These are proof exceptions, not modifications to the frozen C4/C5 code.
Discovering emptiness or singleton status, locating its owner, and performing
additional gate writes still have physical costs. Their benefit cannot be
inferred from a smaller logical certificate interval alone.

The exact-minimum maintenance problem is stronger. For example, old groups
with deadlines `{a:3,b:5}` and `{a:3,b:8}` have the same old minimum and the
same removed record `a`. Their successor minima differ after removing `a`.
An exact-minimum controller needs another observation or retained witness;
the lower-bound controller can safely keep `3`. Min has no subtraction
operation that recovers the survivor minimum from the removed minimum.

Conservative repair can leave stale groups eligible for an unnecessary later
scan. The final exact refresh and its scans remain paid work. An arbitrary
relocation sequence can leave stale evidence in many departed groups; the
algebra alone establishes no constant total maintenance or latency bound.
The earlier false-scan charging argument retains its injective/unclipped
encoding and refresh premises.

## 4. Sharing an actual relocation pass

A direct native table already materializes each moved Record when it grows,
compacts or otherwise changes physical placement. If that same implementation
exposes the actual destination group, the relocation path can read the
Record's native deadline, convert it under the destination anchor, and fold
it into that destination's gate. The law removes a *separate survivor
minimum repair* and can avoid a *second owner traversal*. It does not make
incoming deadline access, conversion or the gate fold free.

The cost ledger must include:

- Reads of the incoming deadline field, even when they share a cache line
  with bytes already being moved. Sharing a line is not proof of no extra
  instruction or no dependency.
- Destination-group discovery, relative-time conversion, gate address
  calculation and reads/writes. Batching can reduce writes but requires an
  actual bounded accumulator or existing group-local work; it is not a
  costless offline reorder of an arbitrary trace.
- Native Record byte movement, moved nested-owner descriptors, rehashing
  work actually performed, temporary capacity and later stale-gate scans.
  Large inline values remain a reverse family against stationary Box
  pointees. No zero-byte-movement claim follows from no Clone/codec call.
- Exact full hash/key collision checks and the actual read/ownership
  contract. The gate neither answers the requested key nor names a safe
  native allocation.

**Hidden-relocation obstruction.** Suppose source group A contains a record
with deadline `30`, destination B has gate `100`, and `now=50`. A table moves
that record into B without exposing the destination to gate maintenance.
A is then refreshed as empty, but B is skipped because `50<100`, despite
its now-due resident. This violates the certificate invariant and the
complete due-record sweep. Retaining an unrelated old bound in A does not
protect B. A wrapper therefore needs real destination notifications, a
proof that this path cannot relocate, or a charged rebuild/fallback.
Assuming that a generic container's internal relocations are harmless is
not an implementation of the law.

Every mutation and gate update must also be hidden from concurrent readers
until the complete successor is admissible. C5 supplies that exclusion with
the region write guard. The law does not make four distributed metadata
fragments atomic or compose independent roots into a transaction. Existing
callback borrows must end before their native Records move.

## 5. Consequences for the next strong control

The C5 arena separates the key directory from native owner storage. Its
positive prepared witness can name a candidate owner index directly, then
validate the current full key under a new guard. A fresh arbitrary key has
no such coordinate. Its ordinary read still follows the exact directory
mapping to the arena; deleting a separate Box allocation does not delete
that lookup dependency.

A strong next control is therefore a conventional direct native table with
the same expiry observations and explicitly maintained physical group gates.
Lookup placement and Record ownership share that table. Gate transport is
performed in each real relocation path, with complete movement accounting.
Prepared bucket hints must still validate current full identity and fall
back after movement or reuse. The control must retain the guarded-borrow,
owned-return, TTL, transaction and durable logical-origin contracts used for
the comparison; changing those contracts is a separate experiment.

This **UNIMPLEMENTED** control is needed before attributing an eventual
ordinary-path benefit to a new storage algorithm. Direct tables, arenas,
conservative summaries and min folds are established techniques. The open
question is whether a complete physically realizable transition can remove
paid work under the admitted semantics and outperform its strong controls.

P's new C4 result supplies a relevant restriction: its exact one-shot death
already carries unique destruction responsibility, so a separate P-style
owner inventory is not a mandatory component to import. Conversely, C5's
occupied arena slots contain the payload itself. They cannot be removed by
renaming them as that redundant inventory. P's retained Root/Entry guards
and old immutable values also require physical lifetime guarantees absent
from a freely moving Vec; see `../audit/pqi-c5-refresh.md`.

I's additive coordinate constructions can sometimes subtract an old
contribution because the chosen values form an additive group. Expiry min
has no corresponding inverse. The useful shared principle is to select the
observation and legal successor certificate first, then pay only for the
evidence its maintenance requires. Here weakening exact minimum to a lower
bound removes departure repair; it does not encode arbitrary native values,
provide a missing locator or substitute an arena index for a durable origin.

## References and review boundary

This specialization builds on this branch's `OBSERVATION_GATES.md`,
`CERTIFICATE_REPAIR.md`, `ARENA_LOCATORS.md` and the actual C5 source freeze.
The refreshed inherited inputs are P implementation
`d48efac4d9cd8680fefe8e925ee2285ef158db4e` / final explanation
`c5311d1e2155723891f223b3983b44a75586ca7a`, Q R4
`b2d44bb17dd83dab6396c24504306b1cb71eec11`, and I R9
`f069b7c3d36924916228ff1df2b6bf03745fe44e`. Their detailed read scopes and
prior-art restrictions are in `../audit/pqi-c5-refresh.md` and
`../representation-review.md`. No cross-track performance is pooled here.

An independent proof/scope reviewer accepted this note's proof body at
SHA-256 `3eba394e3a2ca6804a036c5b33a13d7a9f3e1cc9141c63cf49f62a4c927f3444`,
with no mathematical blocker or requested proof change. This paragraph only
updates that review status; the separate review is recorded in
`../audit/final-contract-review.md`. Acceptance of the scalar proof is not
execution evidence for the unimplemented direct-table control.
