# Final mathematical and semantic claim review

## Scope, independence and current disposition

This is a read-only review of the final report's mathematical and semantic
claims, with a separate independent review of `theory/RELOCATION_GATES.md`.
It ran no compiler, test or benchmark and changed no measured source. The
reviewer previously authored independent lifecycle/semantic tests and the
composition reviews, but did not author the final report, relocation proof,
cell controllers, arena map or guarded Store/durable wrappers.

The measured C5 source remains
`a1d8df5bbb353763d6b5a298525d4c63bb06053f`. A fresh read-only Git diff found
no changes in either crate's source or tests relative to that checkpoint.
The earlier C4 and C5 source-bound reviews remain the implementation evidence;
this document does not relabel inherited tests as new independent proofs.

**Final disposition:** accepted as a scoped research report at the byte hash
below. The corrected mathematical/semantic claims have no remaining blocker
identified by this review. All requested wording corrections were reread in
the completed report, including the additional known-singleton-deadline
qualifier. C5 external tables and their adverse results are now present.
Their consistency with the separately audited result reports was checked;
this review does not claim a second full recomputation of every raw timing
row or replace the identified numerical/binary reviewers. Acceptance is not
a whole-engine performance victory, a global originality certificate or
approval to merge the draft PR into main.

| Artifact | Read/review binding |
|---|---|
| `theory/RELOCATION_GATES.md`, reviewed proof body | `3eba394e3a2ca6804a036c5b33a13d7a9f3e1cc9141c63cf49f62a4c927f3444` |
| `theory/RELOCATION_GATES.md`, final status-only revision | `a45a30864de4569c6880af28639a64a50f51c93eb8634d61534111e5897827a5` |
| `audit/pqi-c5-refresh.md` | `6eac4e75b20da217d4997af251c87f6dcdac4144986562dba1e8a51744c72247` |
| `audit/ci-a1d8df5.json` | `360cc6513f9ecba79a7c6d6c3eb4306c2731bc6c70ea8c762a0cb8d6ea312f57` |
| `REPORT.zh_CN.md` | `847f9b971d17a36038d7fe0755e283131567afc9bd0ea77190f0290e7cb17a53` |

The report's final EOF normalization was independently checked against the
previously reviewed Git index version
`414e0b172ec7d393a4194d285eb4476ea5fc1db57f12e9d68b9562d68c14db9d`.
The old 29,492-byte file is exactly the new 29,491-byte file followed by one
LF byte (`0x0a`). All preceding bytes are identical and the new file retains
one final newline. This binding update changes no report content, proof,
numeric claim or review conclusion; no test or build was rerun.

For the relocation note, restoring only its final review-status paragraph
reproduces the initially accepted proof-body hash exactly. The proof was not
changed after acceptance.

## 1. Auxiliary certificates are not a complete-state quotient

The report correctly retains authoritative state x and describes a family
C(x) of legal auxiliary certificates. A certificate can support a safe
negative decision while an inconclusive result falls back to x. It does
not have to identify arbitrary native values, future borrowed observations
or ownership outcomes by itself.

For each admitted operation and **every reachable** observation o, the
intersection of legal successor certificate sets over the legal predecessor
fibre must be nonempty. Necessity follows from a common observed input
receiving one answer. A fixed order on the finite certificate universe
supplies a selector for sufficiency. This is an existence result; no efficient
finder, finite compact lookup table or machine-cost optimum is proved.

The separate physical-command formulation is necessary and is retained:
unread native payloads cannot be intersected as equal concrete successor
arrays. A common state-relative command must belong to every predecessor's
legal command set, including the stated movement budget. This distinguishes
independent endpoint feasibility from an observable online controller.

The I comparison also retains its missing premises. The singleton exact-cache
condition recovers the row(C P_J) observation requirement; it does not erase
the logical-output or physical-feasibility conditions. The later affine-leaf
kernel annihilation and particular-center condition must not be replaced by
the stronger global fixed-footprint column condition on every adaptive leaf.
No additive inverse for minimum, no encoding of an arbitrary native V and
no free retry of an opaque FnOnce callback follow from I's linear algebra.

## 2. Joint witness counts and transition claims

The report's two displayed fibre counts check out for distinct exact owners
under a strict total order:

- Pair, unique minimum, n at least 2: `(n-1)!` representatives for each fixed
  route bit. The minimum has either first-pair position; swapping that pair
  is a fixed-point-free bit-reversing involution.
- Pair, k tied minima: `k(2n-k-1)(n-2)!/2`. Subtract ordered first pairs that
  contain no minimum and divide by the same involution. The formula includes
  all-infinite deadlines and reduces to `n!/2` when all n owners are minima.
- Single, unique minimum, n at least 3: `(n-1)!/2`, with the minimum fixed at
  zero and a separate ordered pair in positions one and two. The low-occupancy
  encodings are separate cases; the formula is not extended to n below 3.

Static intersection nonemptiness is not enough for the transition theorem.
The actual constructive local rules and exclusive-access premise establish
closure; the report must retain that distinction. Pair's 1/3/2 bounds concern
surviving owners whose positions change. Deletion uses explicit vacancy
transfers; renewal uses a swap with a temporary descriptor transfer. Those
figures are not universal machine-store counts. Single's three-owner renewal
bound has the same cost-model restriction.

These are local family bounds. Finder work, native deadline observations,
route-overflow maintenance, allocations, table growth and enclosing region
synchronization remain outside that count and are still paid. The tight
deletion example is a lower bound for the specified pair family, not for
all possible state-storage representations.

The finite controller checks remain the published bounded scopes: 8,844 /
355,476 for Pair, 7,890 / 346,290 for Single and 39,390 / 1,744,710 for Packed
states/requests. Their overlapping logical universes cannot be summed into
independent universal coverage. General closure relies on the separately
stated parameterized proof. The C3 Box-address lift removes the Key:Ord
requirement only under the live-allocation/exclusive-access premise; it is
not a new lifetime protocol or persistent identity.

## 3. Conservative expiry evidence and relocation

The gate is a lower bound on the minimum **encoded** deadline. The finite
encoding is capped below the distinguished no-deadline value M. Its strict
skip test is sound by monotonicity: a resident due at the selected observation
time cannot be in a group whose valid gate is strictly greater than encoded
now. This says nothing about unvisited groups, deadlines reached after that
observation or globally immediate physical reclamation.

The strongest no-new-observation update has a conditional sharpness premise.
If the actual observation class admits a surviving record with encoded
deadline L, then an incoming encoded minimum e permits no generally greater
bound than min(L,e). Merely describing a survivor as unknown does not prove
that such an attaining state belongs to every richer representation family.
Known empty support or an already known exact successor minimum can permit
a stronger result. Those optimizations are not retroactively inserted into
the frozen C4/C5 runs.
Knowing that a successor has one owner is not itself enough to discover its
unknown deadline. The final report now correctly requires that the sole
owner's deadline already be known from the operation.

The false-scan charging statement remains restricted to the unclipped domain
and exact-refresh premises. A clipped equality can require another false
scan without any intervening mutation. Thus correctness survives clipping,
but an unqualified amortized scan bound does not.

### Independent acceptance of the incoming-evidence law

For physical resident multisets, exact departures D and arrivals I give

\[
E'_g=(E_g\setminus D_g)\uplus I_g,
\qquad L'_g=\min(L_g,\mu_g(I_g)).
\]

Every survivor satisfies the old bound and every arrival satisfies the
arrival minimum. Their common lower bound proves the successor invariant.
The empty-multiset convention makes the same proof cover pure departures,
empty destinations and deadline relabelling. The sharpness argument in the
note correctly requires a realizable unknown survivor attaining L.

The destination's fixed encoding is essential: relative integers from
different anchors cannot be combined as if they denoted the same time.
Scalar idempotence also cannot duplicate an owner, native record or durable
origin. The hidden-relocation counterexample correctly shows that a stale
source-group certificate cannot protect an unnoticed destination arrival.

No proof blocker was found at the two pinned document hashes above. This is
an elementary min-semilattice specialization of the existing certificate
criterion. It can specify how an actual relocation pass shares a paid
observation, but it does not supply destination notifications, free deadline
loads, an owner lifetime proof or atomic multiword publication. The direct
native-table control remains explicitly UNIMPLEMENTED. No new speed result
or worldwide-priority claim follows from this note.

## 4. Native movement, callback admission and ownership

The report correctly distinguishes the common baseline contract from the
stronger C1–C4 resident Box-address invariant. Baseline stores native Records
directly in HashTable and may move them on growth. It lends a protected &V
only for the callback; it does not expose an across-operation pinning lease.

C5 consequently permits normal owned moves after all admitted references
have ended. Current-key hints check bounds, occupancy, full hash, full Key
and current TTL under a new guard. Same-key slot reuse must return the new
current incarnation; another Key must reject the stale candidate and search
again. That does not justify a generation-free old-incarnation handle or
dereferencing any raw cached address after its owner may have been removed.

The tests' !Unpin values are unpinned owned values, not pinned pointees.
Moving a native owner preserves its separate nested allocation; a pinning
promise would require the additional address-stability obligation. Pointer
integers exported by safe callbacks can distinguish representations, so
the claim is refinement of the published contract, not identical traces
for every address-observing program.

The FnOnce/TTL counterexample is valid when renewal stages a deadline later
than the intervening absent read, such as extending 10 to 20. Merely saying
"extend" is insufficient: extending to 10.5 would still permit absence at
11. With the explicit 20 example, neither order of successful renewal and
the completed absent read is legal under live-only renewal semantics.
Writer reservations alone do not block that schedule if reads bypass them.
C4/C5's shared region guards do block it, and no optimistic callback replay
is implemented or inferred.

Exact current location, logical visibility, continuing native permission,
unique destruction responsibility and durable decision remain distinct.
The newer P ownership partition removes P's independent owner index; it
does not delete C5's payload-bearing Occupied slots. P's old Root/Entry
rights cannot be composed directly with a movable Vec. The final report
appropriately attributes the latest fixed P/Q/I inputs and does not import
their timings as measurements of this engine. This report check is not a
third complete unsafe-code or weak-memory audit of P.

The final P refresh at `94f52885509d9a7ae08798ee3c8f7d790ca2bac7` was also
checked against its complete `DISJOINT_COMMIT_FRONTIER.md`. Its same-base
exclusion theorem assumes a fresh View identity on every successful
publication, including logical no-ops, and no resurrection while the expected
allocation is protected. It is an interface outcome restriction, not a
one-physical-CAS-address lower bound. Local footprint validation is explicitly
a different contract. Descriptor status belongs to snapshot interpretation;
raw-word equality and one memoized decision do not establish a common cut
across descriptors. Metadata lifetime must also close all publication and
delayed-installation paths. The report accurately preserves these conditional
premises and the unimplemented, hand-derived-trace status. A Git diff from
the preceding P explanation point shows only documentation/audit files,
with no new P implementation or measurement campaign.

## 5. Durable recovery and codec observation scope

The two wrappers retain sync-before-publication while affected regions stay
protected. New arena capacity is admitted before the hook, and stale directory
coordinates are checked again during apply. Retired-owner vectors and the
declared allocator-failure boundary remain visible; the report must not
describe the entire post-sync stage as allocation-free.

Payload origin is the Put transaction epoch **scoped by Key**. Several keys
born in one frame can share the same epoch. Physical growth and slot reuse
do not create or preserve this logical identity. Replay validates complete
frame metadata and the target incarnation, completes lifecycle replay and
only then filters by the final deadline. This is why early expiry of an old
Put would incorrectly lose a later valid historical renewal.

Lazy final-payload decoding has a deliberately narrower observation contract
than eager decoding of all historical payloads. Equivalence covers accepted
stable-codec logs and restored logical state. It excludes external codec
side effects and the number/order of obsolete Deserialize calls. It also
does not preserve eager rejection of every checksum-valid obsolete payload
that is invalid under the original schema; a later schema change is only
one possible invalid-history case. Framing, CRC and operation-metadata
validation remain required regardless of whether a payload is decoded.

The candidate wrappers expose the reviewed complete operation paths, not
every baseline persistence feature. In particular, their public APIs do not
expose checkpoint or caller-driven group commit. Inherited journal checkpoint
tests do not imply that those wrapper features were implemented or measured.
Neither real-file tests nor process termination establish hardware power-loss
behavior, and there is no accepted durable-throughput superiority result.

## 6. Tests, toolchain and physical evidence boundaries

Both crate roots contain `#![forbid(unsafe_code)]`. This is a claim about the
two authored crates, not an assertion that all dependencies, comparison
engines or inherited P research contain no unsafe code. Their native engines
require no business framework or asynchronous runtime.

The reported 57 C4 and 42 C5 passes each include inherited and adapted tests.
They cannot become 99 novel independent tests, and the repeated debug/release
executions do not create additional distinct cases. The 40,000 C5 reference
operations are four mode executions of the same controlled trace. Finite
state enumeration and barrier-based thread schedules support their stated
invariants without becoming a complete weak-memory verification.

The exact Rust 1.100.0 research workflow is separate from the preexisting
repository's stable-toolchain CI. A passing source CI does not identify a
future benchmark binary by itself; the measured source/ELF bindings remain
separate receipts.

The report counts per-run aggregate records, not individual request samples.
The retained checkpoint counts sum as `129+96+180+522+420=1347`, and C5's
`240+60+60+60=420` distinguishes its four passes. Cross-run medians and ranges are distinct from pooled quantiles;
the unarchived per-operation timestamps cannot be independently reconstructed
from those summaries. Endpoint RSS/PSS is not a continuous peak, unavailable
PMU fields stay unavailable, and logical affinity does not prove physical
exclusivity. Small differences with overlapping three-run ranges do not
support a significance claim.

The byte GET/SET comparison excludes native FnOnce, native owned return,
multi-key atomic transitions and durability. Valkey's process/socket cost
cannot establish a faster local state-storage algorithm. Prepared-read and
expiry advantages alone do not establish the user's whole-engine objective.
The final report's explicit statement that this objective remains unmet is
correct and survived the completed table update.

The completed C5 external table matches the independently audited external
report's rounded throughput medians. It keeps arena slower than its boxed
control on all four ordinary-path medians, mixed/read leaders separated,
the exact common byte-operation scope and the fact that existing-record
replacement already reuses the Box. The named adverse tail observations
also match the detailed native/external reports. Cross-run ranges remain
visible, and neither a precise small causal regression nor a uniform tail
ranking is asserted. The 621 million measured and 6 million warmup external
operations are explicitly separate from the 120 retained per-run rows.

## 7. Corrections resolved before final report binding

The reviewer sent the author the following wording corrections and confirmed
every item in the final report hash above:

1. Quantify the selector intersection for every reachable observation and
   restrict the fibre to legal predecessor certificates.
2. Specify deadline 20 in the FnOnce/TTL counterexample.
3. State the realizable-survivor premise for gate-update sharpness.
4. Include checksum-valid but originally invalid obsolete payloads in the
   lazy-codec non-equivalence boundary.
5. Scope gate non-omission to the visited groups and chosen sweep time.
6. Preserve exact resident multiplicity and destination encoding in the
   relocation formula.
7. State absence of checkpoint/group-commit wrapper features.
8. Describe movement bounds as displaced-owner counts, not machine operations.
9. Require an already known sole-owner deadline for the singleton exception;
   cardinality one by itself reveals no deadline.

These were documentation corrections; no frozen core or measured row was
changed and no benchmark was rerun for them. The new scalar proof and the
final report's mathematical/semantic claim boundaries are accepted at their
recorded hashes. Future direct-table, compressed-hint, paged-arena or
descriptor work remains a separate unimplemented research task with its
own required correctness and physical evidence.
