# Read-only P/Q/I refresh for #42

Date: 2026-11-29; performed by the separate theory/source reviewer, not the
lookup or direct-native implementation author. No remote research branch or
Issue was mutated by this review. No previous benchmark was replayed.

## Latest published checkpoints observed

| Track | Issue body checkpoint | Measured/implemented source | Body updated UTC | All comments read |
| --- | --- | --- | --- | ---: |
| P / #33 | `94f52885509d9a7ae08798ee3c8f7d790ca2bac7` | `d48efac4d9cd8680fefe8e925ee2285ef158db4e` | 2026-11-29 11:35:33 | 18 |
| Q / #34 | `b2d44bb17dd83dab6396c24504306b1cb71eec11` | `e3044069ffa13af9d0ee42740cb25db460f3d146` | 2026-11-29 10:45:15 | 3 |
| I / #24 | `f069b7c3d36924916228ff1df2b6bf03745fe44e` | final tree gate `b3e9a72532474f62e3a9113552843ffa9e16531a` | 2026-11-29 10:51:58 | 10 |

The latest bodies and complete comment lists were retrieved again during this
review. Q's three comments end at R3, while the later body points to R4; the
later fixed body checkpoint takes precedence. I's continuation #40 was also
read and still points to R9. No later published implemented result was found.
This is a timestamped read, not a promise that remote work cannot advance later.

Remote sources:

- [P issue](https://github.com/nazozero/nazo-state/issues/33), latest
  [comment](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7255212831).
- [Q issue](https://github.com/nazozero/nazo-state/issues/34), latest retained
  [comment](https://github.com/nazozero/nazo-state/issues/34#issuecomment-7254454336).
- [I issue](https://github.com/nazozero/nazo-state/issues/24), latest
  [comment](https://github.com/nazozero/nazo-state/issues/24#issuecomment-7254720972),
  [next issue #40](https://github.com/nazozero/nazo-state/issues/40).

## Fixed files actually inspected

The entire current source texts below were retrieved by exact Git ref, in
addition to reading the current Issue bodies/comments and the inherited C5 audit.

| Fixed file | Git blob SHA returned by connector | Consequence for #42 |
| --- | --- | --- |
| P `research/native-lifetime/theory/DISJOINT_COMMIT_FRONTIER.md` at `94f5288` | `f2337411884fdcce1efce589fe94fec5f0c3b966` | Global expected-View outcome restriction is separate from physical global CAS; descriptor interpretation and reinstallation capabilities need their own lifetime coverage |
| Q `research/identity-projection-round5/theory/PHYSICAL_COST_MODEL.md` at `b2d44bb` | `3464b4f1148e9e2d8a77fd5fdf7184a1a28b1610` | Separate semantic observation, executed work, line support and address dependency; implicit control overhead cannot be dismissed as a theorem's unavoidable cost |
| I `research/issue24-round5/theory/ADAPTIVE-COMPLETION.md` at `f069b7c` | `dc7f4ba695b835cb28a4cf3b1438bd8770d5d4b8` | Condition on the actual observation fiber; preserve current-output and future-cache obligations; finite optimal recurrence is not an implemented cheap planner |

- [P exact source](https://github.com/nazozero/nazo-state/blob/94f52885509d9a7ae08798ee3c8f7d790ca2bac7/research/native-lifetime/theory/DISJOINT_COMMIT_FRONTIER.md)
- [Q exact source](https://github.com/nazozero/nazo-state/blob/b2d44bb17dd83dab6396c24504306b1cb71eec11/research/identity-projection-round5/theory/PHYSICAL_COST_MODEL.md)
- [I exact source](https://github.com/nazozero/nazo-state/blob/f069b7c3d36924916228ff1df2b6bf03745fe44e/research/issue24-round5/theory/ADAPTIVE-COMPLETION.md)

Local inherited files were read at the `1913b57` starting checkout:
`CONTRACT.md`, `theory/RELOCATION_GATES.md`, `theory/OBSERVATION_GATES.md`,
`theory/ARENA_LOCATORS.md`, `theory/CERTIFICATE_REPAIR.md`, and
`audit/pqi-c5-refresh.md` under `research/round5-integrated/`. They are historical
proof/contract evidence; this review does not overwrite their status or timing.

## What can be inherited, and what cannot

P's unique-death ownership partition removes redundant ownership bookkeeping in
its protected-View construction. #42's occupied native slots are the actual V
support and cannot be deleted as though they were that redundant map. The
new P multi-partition note remains conditional and unimplemented; it supplies
counterexamples to fractured descriptor interpretation and delayed installation,
not an accepted replacement for the ordinary callback/guard contract.

Q's physical controls show why one shared representation bit is insufficient as
a performance argument. Exact key equality, arbitrary full-hash collision,
actual relocation, growth, native byte movement and stronger explicit controls
remain mandatory. Its counting-word and implicit-permutation results cannot be
promoted into a claim that the planned direct table is a new dictionary family.

I's current-coordinate theory supports precise observation accounting. It does
not supply an inverse for min, free query planning, or permission to discard
unobserved native objects. The source-envelope derivation in
`../theory/FOUNDATIONS.md` preserves the residual native state and exposes the
precision debt explicitly. Its finite checker is new bounded proof-support
work, not another execution of I's existing 481-row timing campaign.

## Primary-source boundary

This refresh consulted Abseil's primary Swiss Table design and the authors'
POPL 1977 abstract-interpretation page for the specific mechanisms used in the
new derivation. It also checked std's documented NonZero niche and Vec byte
capacity guarantees. It does not claim a comprehensive worldwide priority
search, nor does it relabel flat storage, conservative minima, source-bound
propagation, or packed coordinates as newly invented algorithms. References and
live-document version limits are in `FOUNDATIONS.md`.

---

## Addendum — round-six publication refresh, 2026-11-29 13:04 UTC

The preceding sections are the historical refresh used for C1. They are not
rewritten to imply that later work already existed at that freeze. This
addendum rereads fixed P/Q checkpoints and current Issue comments while #42's
unchanged C2/C3 timing continues. No P/Q benchmark or model was rerun, and no
#42 measured source was changed to inherit the following material.

The Issue bodies still displayed round-five recovery entries. The current
comments supplied the later round-six checkpoints: #33 had 23 comments and
updated at 13:00:21 UTC; #34 had seven comments and updated at 12:48:23 UTC.
Their five/four new comments respectively were read in addition to the earlier
complete lists. #24 still named `f069b7c3d36924916228ff1df2b6bf03745fe44e`, with
ten comments and unchanged 10:51:58 UTC update time; #40 still had no comments.

| Track | Latest completed evidence observed | Actual measured source | Later source-only state, if any |
| --- | --- | --- | --- |
| P / #33 | `987f4b4e1b7fcd80739bcd702642e61c311b71d0`, branch `research/33-local-frontier-round6` | `e6365ab504eba8e254b7bf10d09a447700c22b2b` | `64a6e84822312dd063ddc85bf4a1267eb6d156f1`: new inline Scoped implementation/source gate; no completed followup measurements published in the observed comment |
| Q / #34 | `2343feb8c162c3caa46c47810893d5f25686095a`, branch `research/34-observation-round6` | `fb36243217146078742078e290151b63f491d231`; Rust implementation unchanged from `81c3335db42287880aedf10ca2daa792a4142ed7` | Focused long-key/collision followup planned; no result inherited here |
| I / #24 and #40 | `f069b7c3d36924916228ff1df2b6bf03745fe44e` | Existing R9 evidence unchanged | No later fixed result observed |

Q's two source identifiers are deliberately separate: R1a `fb362432` changes
the offline metadata launcher's host filter, not the Rust implementation. The
fixed R2 recovery and measurement review identify R1a as the measured source;
calling R1 `81c3335` the complete launch/source checkpoint would lose this fact.

### P: scoped admission is useful; ordinary complete paths still decide

The fixed [P measurement review](https://github.com/nazozero/nazo-state/blob/987f4b4e1b7fcd80739bcd702642e61c311b71d0/research/local-frontier/review/MEASUREMENT_REVIEW.md)
and [native source review](https://github.com/nazozero/nazo-state/blob/987f4b4e1b7fcd80739bcd702642e61c311b71d0/research/local-frontier/review/CODE_REVIEW.md)
were read together with RESUME and the experiment contract. The completed
336-process campaign admits the actual ordinary callback/native API, instead
of charging it for the earlier research-only global Root/history semantics.
The projected mode narrows directory permission to an immutable native Node;
the simpler Scoped mode keeps permission throughout the callback. Synchronous
owning return/destruction remains paid in both, and the same-layout lock plus
actual inline Baseline remain separate controls.

The useful inherited observation-reuse argument is specific. While one writer
gate remains continuously closed, the already required drain loads record
whether any nonempty exact projection survives. An all-empty result permits
skipping a second death scan. Locked and nonprojecting Scoped modes cannot need
an exact-projection scan in the first place. This removes a concrete redundant
scan; it is not permission to omit native lifetime coverage or to assume all
participant slots became empty at one simultaneous snapshot.

The [R3 result comment](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7256086024)
and fixed review retain both sides of the result. Seven hot-key readers had
Scoped median 321.667 Mread/s against actual Baseline 9.082 Mread/s. Four
disjoint writers instead favored Baseline 84.774 Mwrite/s over Scoped 59.784.
With three readers/four disjoint writers, Scoped's read/write medians were
2.608/28.697 Mops/s versus Baseline 9.365/35.143: both roles regressed. The
4-KiB condition changes the read/write balance rather than winning both roles.
Paired read operations acquire transaction writer gates and therefore cannot
be used as evidence for the point-read projection mechanism.

These are retained shared-guest findings, not fresh #42 observations. P's
smallest reader-latency sample count was 88, and some runs had fewer than
1,000; those P99.9 values do not establish stable extreme-tail improvements.
This refresh does not rerun or independently recalculate P's 26,544-cell
arithmetic audit, and does not inherit it as #42 hardware admission.

The newer [R4 source comment](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7256218049),
[fixed RESUME](https://github.com/nazozero/nazo-state/blob/64a6e84822312dd063ddc85bf4a1267eb6d156f1/research/local-frontier/RESUME.md)
and [inline source review](https://github.com/nazozero/nazo-state/blob/64a6e84822312dd063ddc85bf4a1267eb6d156f1/research/local-frontier/review/INLINE_REVIEW.md)
show that the next implementation is already fixed, not merely proposed. It
restores direct Baseline-style inline Record values and retains only scoped
reader announcements and local TTAS writer admission. It removes Node
allocation, exact projection and Death state. Fixed participants, O(P) writer
drain, per-shard reader metadata and callback-wide writer blocking remain.
The author test receipt and separate static review are published; the planned
108-process, same-new-binary comparison is not a completed performance result
at this observed source gate. No future win or drop-in durable/public API
replacement is inferred.

### Q: preserve the real saved dependency, stop the costly address construction

The fixed [Q decision](https://github.com/nazozero/nazo-state/blob/2343feb8c162c3caa46c47810893d5f25686095a/research/observation-round6/DECISION.md),
[recovery](https://github.com/nazozero/nazo-state/blob/2343feb8c162c3caa46c47810893d5f25686095a/research/observation-round6/RESUME.md),
[source review](https://github.com/nazozero/nazo-state/blob/2343feb8c162c3caa46c47810893d5f25686095a/research/observation-round6/review/CODE.md)
and [measurement review](https://github.com/nazozero/nazo-state/blob/2343feb8c162c3caa46c47810893d5f25686095a/research/observation-round6/review/MEASUREMENT.md)
were read. Its 300-process/5,580-row campaign and 32 separate census rows are
completed fixed evidence, with all rounds retained. Ordinary exclusive-mutation
non-Clone values may move after their borrow ends; stable addresses are an
additional contract rather than an automatic native-value requirement.

The address route truly avoids 261,903 main native-hash routes at the first
reserved split; its same-layout explicit control avoids the same routes. During
natural growth, only 180 of 393,204 routes remain in the four-bit address window.
The 512-key complete-hash-collision census requires 16 colored slabs versus one
unconstrained slab, and those slab allocations remain after deletion to one
resident. These are logical route and requested-storage observations, not
measured hardware load/cache events or allocator/RSS totals.

At n=262,144 with u64 keys, direct inline HashMap's hit/miss/churn medians were
21.154 ns / 10.139 ns / 47.198 ns per pair, versus the address candidate's
35.613 / 13.563 / 70.874. Pointer-based controls still have useful growth/reserve
cases; the decision is not universal dominance. Q explicitly stops expanding
pointer permutations, address coloring and mandatory stable-native allocation,
and starts ordinary implementations from competent direct inline structures.
The remaining long-key comparison is scoped to whether eight cached-hash bytes
save enough rehash work; its outcome is not yet inherited. A bare sequential
map's result does not authorize #42 to remove required guards, TTL, transactions
or durability.

### File identity and consequence for #42

The following fixed Git blobs were checked while reading the files above:

| File | Git blob |
| --- | --- |
| P R3 `RESUME.md` | `ac432dc38fcef6a719641dfc11c12bea18025114` |
| P R3 `review/CODE_REVIEW.md` | `0acb1faa0417882c85d3cb4ca97eb192890a03d5` |
| P R3 `review/MEASUREMENT_REVIEW.md` | `884f1205a64f3e3e42b2b13fc18aab5f22002904` |
| P R4 `RESUME.md` | `9c6b40fa5da40254c12bef99610dc8b3bb8ef11d` |
| P R4 `review/INLINE_REVIEW.md` | `14c4cef1639c1b3fe96f4787a43b5199cff9a9f8` |
| Q R2 `RESUME.md` | `4d271215910b02c88ed3a008b0d19a7df9e9ea65` |
| Q R2 `DECISION.md` | `d2193e3d3c164ebcf0beb5a0e3ca9cdc990d3db7` |
| Q R2 `review/CODE.md` | `a6967b58265ae09fe0d10648e7dc36abe8cf57c3` |
| Q R2 `review/MEASUREMENT.md` | `f92452d1c6ee3039a47e148f2f77357bc13fda20` |

Both updates support the corrected selection rule already used by #42: choose
the shortest correct complete path and retain mature strong controls. A real
local saved dependency or a hot pure-read advantage must survive ordinary
negative reads, mutation, allocation, contention and lifetime costs before
becoming a general engine decision. These findings justify the direct-native
and grouped-Swiss controls already frozen; they do not retroactively change
those sources, merge another track's prototype, mix its measurements into #42,
or remove the requirement for independent review before any main merge.

---

## Current addendum — completed P R5 / Q R3, 2026-11-29 13:12 UTC

This newer fixed evidence supersedes the **current-status** portions of the
13:04 snapshot, which remains a correct historical record. In particular,
P's inline followup is now measured and independently audited; it is no longer
an unmeasured source gate. No experiment was repeated by #42 to obtain this
refresh, and the active #42 engine/measurement sources remain unchanged.

| Track | Current completed publication | Measured source and status |
| --- | --- | --- |
| P / #33 | `98466791c8bf957151604f7786b564a4ac48e89e` | Inline followup source `64a6e84822312dd063ddc85bf4a1267eb6d156f1`; 108 processes / 324 role rows complete; final synthesis remains next |
| Q / #34 | `dcd79a70eea2dbd3939fddb242e87d7d79342efc` | C1 source `fb36243217146078742078e290151b63f491d231`, C2 source `2343feb8c162c3caa46c47810893d5f25686095a`; both campaigns complete, same Rust and same ELF |
| I / #24 and #40 | `f069b7c3d36924916228ff1df2b6bf03745fe44e` | No newer implemented evidence observed in this refresh |

### P: the minimum inline followup now has both positive and negative evidence

Read the exact [R5 recovery](https://github.com/nazozero/nazo-state/blob/98466791c8bf957151604f7786b564a4ac48e89e/research/local-frontier/RESUME.md)
and [independent inline arithmetic receipt](https://github.com/nazozero/nazo-state/blob/98466791c8bf957151604f7786b564a4ac48e89e/research/local-frontier/review/inline_measurement_audit.json).
The receipt reports pass for 29 source bindings, all 108 stdout hashes, 648 rate
equations, 108 final-version equations and 8,532 summary numeric cells. Its
scope is explicitly retained-data arithmetic, not another performance run.
The fixed actual binary is
`d9fdc5d7e46efe30789135849bfeac8056955e60f23af876bda839bcd990dd71`.

The receipt's raw-derived comparison table gives these separate three-repeat
role medians in Mops/s; all three backends were measured in that same new ELF:

| Condition / role | New Inline Scoped | Old Node Scoped | Actual Baseline |
| --- | ---: | ---: | ---: |
| Seven hot-key readers / read | 358.433 | 324.769 | 8.587 |
| Four disjoint writers / write | 90.691 | 60.514 | 82.234 |
| Ordinary mixed-disjoint / read | 2.675 | 2.535 | 9.540 |
| Ordinary mixed-disjoint / write | 42.323 | 29.750 | 35.095 |
| Hot pair / read transaction | 1.801 | 2.417 | 0.034 |

Removing Node/projection/death overhead preserves the hot read benefit and
improves pure disjoint writes in this experiment. Ordinary mixed readers still
regress while writers improve; this is not a general replacement. The R5
recovery also explicitly rejects interpreting hot-write wall throughput as a
compute-cost win: CPU cost per completed write rises and throughput ranges
overlap. Pair reads remain exclusive transactions, with all three Baseline
pair-reader latency runs below 1,000 samples (846/895/932). The preceding
sample-count and shared-host qualifications therefore remain operative.

The new native representation still has fixed participants, callback-wide
permission, per-shard slot metadata, O(P) writer scans and blocking progress.
Its result supports considering that scoped admission only when the actual
workload justifies those costs. It does not authorize importing fixed-participant
registration or unsafe permission machinery into #42 merely to reproduce one
hot-read number. P explicitly stops further matrix expansion/tuning for this
round; #42 inherits the result and boundary, not another pending benchmark.

### Q: long keys settle the remaining cache decision without extending colors

Read the exact [R3 recovery](https://github.com/nazozero/nazo-state/blob/dcd79a70eea2dbd3939fddb242e87d7d79342efc/research/observation-round6/RESUME.md),
[completed Chinese report](https://github.com/nazozero/nazo-state/blob/dcd79a70eea2dbd3939fddb242e87d7d79342efc/research/observation-round6/REPORT.zh_CN.md)
and [Baseline source audit](https://github.com/nazozero/nazo-state/blob/dcd79a70eea2dbd3939fddb242e87d7d79342efc/research/observation-round6/BASELINE_AUDIT.md).
The final total is 318 processes, 5,886 aggregate rows, 660 summary cells and
32 separate census snapshots. The planned 18-process/306-row long-key/collision
followup has finished; no Q timing/build/test remains running at this checkpoint.
The draft [review PR #44](https://github.com/nazozero/nazo-state/pull/44) is an
inspection entry, not a main merge.

For 16,384 64-byte keys, the report's no-cache versus cached-hash controls show
from-empty growth medians 193.255 versus 133.816 ns/entry, first reserve 1.696
versus 1.215 ms, and shrink 0.856 versus 0.425 ms. Reserved construction reverses:
71.839 versus 84.145 ns/entry. These complete-path observations refute globally
deleting cached full hashes merely because a short-u64 case favors the smaller
record. They also include layout/API/codegen differences, so the entire gap
cannot be assigned to one hash calculation. Complete collisions do not acquire
new discriminating information from a full-hash cache.

The final decision remains to stop color/pointer-permutation expansion and use
ordinary mature inline storage where its contract suffices. Baseline already
has inline records, conditional finite-TTL clocks, guarded native lifetimes,
cached rehash hashes and hash/shard-only PreparedRead. A second lookup in a
transaction application can be needed after growth or earlier mutation; an
extra call is not proof of removable work without the corresponding lifetime
and relocation argument. These conclusions directly support preserving strong
Baseline controls and the narrow current-key coordinate contract in #42.

Fixed blobs read for this final refresh:

| File | Git blob |
| --- | --- |
| P R5 `RESUME.md` | `afb99fce5e3cb5a7a63aaaa0c511b6a3606dee20` |
| P R5 `review/inline_measurement_audit.json` | `055142a4def1835086e041a323085574652b70ba` |
| Q R3 `RESUME.md` | `0f161355f488d392f1baabcd01a6f951ef1c035e` |
| Q R3 `REPORT.zh_CN.md` | `c6e31e79fb2f96700b9111818ff9acc3e4c0b4b4` |
| Q R3 `BASELINE_AUDIT.md` | `50884ffda9ae11790212608d76d36c66e5aaa28b` |

No broad win, novelty requirement, PMU result or physical-isolation approval is
inherited. P, Q and #42 retain distinct binaries, workloads, semantics and time
intervals; their medians are not pooled or used as interchangeable denominators.

## Final integrated-report semantic review, 2026-11-29

The theory/source reviewer read the stabilized Chinese report, recovery entry,
README, minimum-cost model and proposed capacity note. **No semantic or
mathematical publication blocker found in this scope.** This is a non-author
review of the integrated report; the reviewer participated in the earlier
grouped-table design discussion and wrote the foundation and external-result
audits. It is not the external independent review required before a main merge.

The report correctly inherits the completed P R5 / Q R3 evidence above rather
than the earlier pending status. It preserves P's ordinary mixed-read regression
and participant/writer costs, Q's decision to stop color expansion and retain
conditional long-key hash caching, and I's unchanged fixed boundary. It does
not pool their different measurement contracts with #42.

The minimum-cost statements are contract obligations, not CPU lower bounds or
an optimality proof. Native and encoded expiry bounds now use separate units;
hash routing cannot manufacture arbitrary independent TTL information. Current
key hints retain exact validation and fresh borrow permission. The coarse
`a*S + b*N/S + c` model is explicitly conditional, and later C3 configurations
are not recast as contemporaneous causal comparisons. The smaller replacement
leaf proposal remains unimplemented and charges its potential extra native
movement; it is not reported as a measured saving.

The external table and exact-state claims agree with this reviewer's accepted
672-row audit and its complete numerical summary. Detailed native/census/CI
numerical verification has separate named reviewers/receipts and is not claimed
as a new execution in this semantic review. No engine or checker was rerun here.

Reviewed file SHA-256 values:

| File | SHA-256 |
| --- | --- |
| `REPORT.zh_CN.md` | `584cec4e2368664c130d1178a9e4c76ead33e0781a62c2e01178e23162bff95f` |
| `RESUME.md` | `06aa5896f1675db4fcf49a422277b741eef728c079d0a6770eb0cbd6ce17a817` |
| `README.md` | `24ae181bd6b3e0b7dac21c123576a15144b6b13cfaea1b69aa7e68ba74a111c4` |
| `theory/MINIMUM_COST.md` | `b9646c35f3c810e7242aeff81047d433021cc3d4e608e27d54ddf60e618d097a` |
| `audit/NEXT_CAPACITY_NOTE.md` | `1e0201456c5fd55eaf38bcbe883072dc86bcc382b9128e59ff113561a81bd610` |

## Closing refresh: P final recovery checkpoint, 2026-11-29

P has since published its final round-six recovery checkpoint
[`2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`](https://github.com/nazozero/nazo-state/commit/2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9),
with [draft review PR #45](https://github.com/nazozero/nazo-state/pull/45).
This is the latest **recovery/report entry**, superseding the earlier statement
that final synthesis remains next. It does not replace the frozen Inline data
`98466791c8bf957151604f7786b564a4ac48e89e` or measured source
`64a6e84822312dd063ddc85bf4a1267eb6d156f1`. The original 336-process source/data
pair also remains `e6365ab5` / `987f4b4e` as recorded above.

The reviewer read the fixed final Chinese report, the exact RESUME delta from
R5, the measurement-review wording correction, and `final_report_audit.json`.
The ten-file R5-to-final diff contains reports, review/receipt files, recovery
documentation and an artifact-audit script; no measured implementation or raw
campaign data changed. The final report's SHA-256 was recomputed from its Git
blob as
`435b0c6b372491e2840002f9a8c0dcf1f0d18685072884a73ec289fc66914382`,
matching the committed final report receipt. No P audit, native test or timing
campaign was rerun by #42 for this refresh.

The final report corrects a counting label that also appeared in the earlier
13:12 refresh: **26,544 and 8,532 are matched summary cells, not all numeric
cells.** The first comprises 22,428 numeric values, 3,780 empty values and 336
repeat counts; Inline comprises 7,164 numeric values, 1,260 empty values and
108 repeat counts. This refines the audit's stated scope without changing any
performance observation. Its separate first-report display check is 298 numeric
entries plus 28 absent-role markers, not 326 numerical observations.

All **444 formal processes** are complete: 336 original plus 108 Inline.
The earlier 24-process development smoke remains noncomparative admission
evidence and is not added to that accepted performance total. Recovery must not
rerun these completed campaigns merely to rebuild context. P's fixed-participant
Inline API still omits prepared reads, dynamic registration, synchronous
durability, full snapshots and long guards; its pure-read/independent-write
benefits do not erase mixed-reader regression, hot-write CPU cost or those API
boundaries. Baseline remains P's ordinary default. Q and I inheritance is
unchanged by this report-only refresh.

| Fixed final P file | Git blob |
| --- | --- |
| `REPORT.zh_CN.md` | `7a8499c7998d333b4c2df06479002228b8765347` |
| `RESUME.md` | `17589b7e089855a4ef3410c11fe725bc8c352dfc` |
| `review/final_report_audit.json` | `d83edf4b8c1da72081f207780a9fbbc8d8935c82` |

The corresponding two metadata edits in #42's report §2 were also reviewed.
Reversing only the new P recovery-pointer phrase and the summary-cell label
sentence reproduces the previously reviewed report SHA-256 `584cec4e...` exactly.
The updated report is
`d41cf1c3140b50891442387084622e2b2626bdad2dc2b2848253dfb051864b37`.
Thus no #42 performance number or other report content changed in this delta;
the earlier semantic review remains valid, with the new P entry now current.
