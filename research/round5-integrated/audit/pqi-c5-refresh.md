# P/Q/I refresh at the C5 timing freeze

Read-only refresh completed at 2026-11-29 11:29 UTC while the C5 matrix was
running. No compiler, test or benchmark was run, and no measured source was
changed. The local C5 source checkpoint is
`a1d8df5bbb353763d6b5a298525d4c63bb06053f`.

## Fixed inputs actually inspected

| Track | Published entry observed | Fixed source/result used | Read scope |
|---|---|---|---|
| P | [#33 latest C4 audit comment](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7255083687) | Documentation/audit `49869dabe17e96b02232cbd8f3b3feb538220005`; implementation `d48efac4d9cd8680fefe8e925ee2285ef158db4e`; both datasets `2551d66e1635c1d422e3e094dbc27f86b23fd82d` | Full `OWNERSHIP_PARTITION.md`, current `RESUME.md`, first 180 lines of `PARTITION_REVIEW.md`, evidence/verdict section of `C4_MEASUREMENT_AUDIT.md`, and actual ownership fields, commit, collect, recovery and Domain Drop source paths |
| Q | [#34 current R4 body](https://github.com/nazozero/nazo-state/issues/34) and its three published fifth-round comments | `b2d44bb17dd83dab6396c24504306b1cb71eec11` | Current issue navigation confirms the already inspected R4 report/finite-width correction; no newer fixed result was observed |
| I | [#24 current R9 body](https://github.com/nazozero/nazo-state/issues/24) and latest R9 comment | `f069b7c3d36924916228ff1df2b6bf03745fe44e` | Current issue navigation confirms the already inspected R9 result; new follow-up [#40](https://github.com/nazozero/nazo-state/issues/40) was read in full and has no comments/executed new checkpoint |

These issue observations are a snapshot, not a promise that the branches will
remain unchanged. The P implementation was inspected selectively for the
new composition; this is not a third complete unsafe-code or weak-memory audit.
Its two source reviews and bounded model remain separately attributed.

The subsequent fetched P head
`c5311d1e2155723891f223b3983b44a75586ca7a` completes the report, navigation,
final artifact audit and independent report review. Its diff from `49869da`
contains only those four documentation/audit files; the implementation,
ownership proof and measured data are unchanged. This refresh additionally
read that report diff and the complete
[`C4_REPORT_REVIEW.md`](https://github.com/nazozero/nazo-state/blob/c5311d1e2155723891f223b3983b44a75586ca7a/research/native-lifetime/sources/C4_REPORT_REVIEW.md).
Use `c5311d1` as the final explanation pin and retain the separate source/data
pins above. The review preserves the whole-expected-View conditional-CAS
contract, complete region interpretation closure, role-specific adverse
tails and target-covering permission requirements. It does not publish a new
P algorithm or another measurement campaign.

## P C4 removes an implementation cost that earlier synthesis still charged

The earlier P C3 discussion in `representation-review.md` correctly charges
its birth-owner inventory and collector Owner HashMap. The new
[ownership partition proof](https://github.com/nazozero/nazo-state/blob/49869dabe17e96b02232cbd8f3b3feb538220005/research/native-lifetime/theory/OWNERSHIP_PARTITION.md)
shows that those structures are not required by the same P interface. At
public boundaries, unique native destruction responsibilities form the
disjoint multiset partition

\[
\mathcal A_D=S_{\rm current}\uplus\biguplus_{i\in J}D_i\uplus C,
\qquad D_i=S_{i-1}\setminus S_i.
\]

Here `J` contains still-owning publication edges and `C` contains consumed,
pending deaths. Private births, collector-local cut bundles, destruction
batches and externally returned owners are explicit additional terms during
their transitions. A raw descriptor occurrence is not another ownership
token. No-resurrection and one-shot edge consumption make a valid pending
death both permanent-absence evidence and the unique destruction obligation.
It therefore needs no independently arriving birth-owner registration or
address-index lookup before an eligible death is reclaimed or returned.

This is a concrete example of a certificate removing a second paid subsystem,
but its ownership part is an operational linear resource. Merely knowing the
proposition that an allocation is absent does not create unique destruction
permission. The certificate-repair criterion must include the conserved
obligation and its legal transitions if it is used to describe this result.
The P proof explicitly credits hazard-pointer retirement responsibility as
prior art; no universal originality claim follows from this instance.

The actual `edge-ownership` source omits both `View.births` and the collector
native Owner map. It retains exact death vectors, participant scans,
historical-support membership, metadata copying, one root CAS, native
allocation/destruction and final draining. The
[C4 measurement audit](https://github.com/nazozero/nazo-state/blob/49869dabe17e96b02232cbd8f3b3feb538220005/research/native-lifetime/sources/C4_MEASUREMENT_AUDIT.md)
reports both favorable and adverse complete-path conditions: eliminating the
index does not remove the legal full-hash-collision/held-Root reverse family.
No P timing is imported into the C5 comparison or re-audited here.

Two implementation boundaries matter to any future use. A successful
publisher can pause while subsequent commits and collection destroy its
proposed View and a new Entry. Its success cleanup must therefore use only
local metadata; the inspected code disarms private native cleanup before CAS
and clears only the local Vec length on success. Also, eligible native deaths
need an owning RAII batch or another unwind-safe transfer. A naked descriptor
batch followed by direct destruction can lose the remaining obligations when
the first native Drop panics. Neither condition is discharged by a set-only
reachability proof.

## Exact consequence for the moving C5 arena

C5 does not contain P C3's redundant birth-owner index. `Slot::Occupied` is
the native Record storage itself; directory IDs only locate those Records.
The vacant-slot free chain shares storage with the disjoint vacant state.
Deleting that arena on the ground that P deleted an Owner HashMap would
delete the payload representation, not a second copy of ownership evidence.
The ordinary safe enum already gives C5 one native destruction owner.

The guard domains also differ. P Root/Entry permissions retain old immutable
values and their physical allocations across later publications. C5 callback
references end before its region can be written or its Vec can move. Its
prepared numeric hint denotes a possible current key and must be validated
again; it conveys neither a borrow permission nor old-incarnation identity.

**Counterexample to direct composition.** Retain a P-style Root exposing
`&V` from C5 slot `i`, then permit the shard to grow its Vec or replace that
slot while the Root remains usable. Growth can invalidate the reference;
replacement can destroy its old value. A generation counter can reject a
stale index lookup but cannot repair an already issued native reference or
supply the old immutable value. Full current hash/key validation likewise
does not restore old-snapshot meaning. If the Root instead participates in
the shard guard, it prevents the movement; that is a changed admission and
progress contract with a real holding cost.

A page/chunk arena with stable protected storage, distinct incarnation
evidence and explicit old-version ownership is a possible future family,
already marked unimplemented in `ARENA_LOCATORS.md`. Its page lookup, slack,
retention and admission costs must be charged. P's C4 partition is a useful
constraint for such a design, not permission to omit those costs or to add a
collector to the present guarded engine without benefit.

## Q/I refresh and C5 claim boundaries

Q remains at R4: its finite hash-width qualification, stronger explicit and
native Swiss controls, whole-path negatives and grouped-architecture prior
art remain in force. C5 H2/H4 uses no native-address ranking, so Q's stable
Box identity lift is no longer a prerequisite for these modes. C5's 48-bit
fingerprint still filters candidates only; the exact full native hash and
key remain authoritative. A reduction in ranking work is not evidence that
the current owner lookup or overflow count can be deleted.

I remains at R9. Follow-up #40 asks which currently observed derived images
should remain active and how activation/conversion is paid. It does not
publish another executable result. The relation to C5 is the already stated
one: expiry observation permits a conservative gate, whereas arbitrary
native identity, ownership and durable origin are not erased by that gate.
I's additive-coordinate inverses do not provide an inverse for deadline min.

The C5 README, source validation receipt, independent composition review,
and fixed native/external plans were read during this refresh. They preserve
the necessary scope: 42 tests in each debug/release mode include inherited
tests; type sizes are target-specific compiler layout observations; the
prepared path changes its witness as well as storage; growth may move outer
Records; high-water holes and large inline payload growth are not measured
by the preallocated steady-population stream. The external byte screen does
not establish transactional, TTL, persistence or native owned-return
superiority over Kevy or Valkey. These boundaries must remain in the eventual
performance report. This read is a claim-boundary check, not an independent
review of the map implementation authored by this same agent.

The next meaningful control is a native direct table with the same gate
observations and explicit owner-movement accounting. C5's current-key owner
hint can bypass its directory on a later call, but a fresh arbitrary query
does not already know an arena coordinate. It still needs the exact
key-to-owner map or a paid search/placement mechanism. No address-dependent
ranking, free-list invariant or death token supplies that missing locator.
Merging the ordinary lookup representation with native ownership may remove
a dependency; its new movement and gate-repair costs need a separately
frozen matched experiment. This is an unimplemented research direction,
not a consequence of the C5 prepared result or a new originality claim.


## Final publication refresh: P disjoint-commit boundary

Read-only check at 2026-11-29 11:46:04–11:46:34 UTC found P checkpoint
94f52885509d9a7ae08798ee3c8f7d790ca2bac7 in #33 comment7255212831.
Relative to c5311d1 it adds one commit touching RESUME, final-audit and the
new DISJOINT_COMMIT_FRONTIER / DISJOINT_FRONTIER_REVIEW notes. The C4
implementation, measured data and reviewed result report are unchanged.
Both the representation reviewer and the integration author read the complete
new theory and independent review. The theory SHA-256 is
cf160315d0ab8a56aef7fc19ebb09d698ef8dd6e76eaf997c2654d551179e40a.

The full expected-View interface forbids two successes from the same base,
including no-op publications. This is an outcome restriction, not a lower
bound forcing one physical CAS word. Local read/write validation would be a
different transaction API. A shared descriptor's changing decision state
belongs to the interpretation closure required by snapshot validation;
stable raw addresses and per-descriptor memoization do not establish a
common cross-descriptor cut. Its ownership proof must cover every shard
publication, reader/helper and delayed installer capability. The native
one-shot-death partition does not automatically protect that descriptor.
Likewise, native per-shard partitions compose under fixed identity homes,
not unproved live migration between shards.

These are conditional theorems and hand-derived counterexamples, not a new
implemented engine, model-run receipt or performance result. They constrain
future concurrency work in #42 and do not invalidate guarded C5 native moves:
C5 grants no cross-operation retained Root permission and uses no shared
transaction descriptor. I remains f069b7c3 (comment7254720972); Q remains
b2d44bb (latest comment7254454336 predates the current body checkpoint).
