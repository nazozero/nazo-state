# Final independent semantic and evidence-boundary review

**Result: passed for the four document identities below; no remaining semantic blocker.** This review covers conclusions, source/contract claims, provenance and links. The separate `full_harness` review owns final numerical recomputation. No benchmark, large raw-record read, numerical re-audit, production edit or remote write was performed here.

## Final reviewed documents

| Document | SHA-256 |
|---|---|
| `REPORT.zh_CN.md` | `38640a73e54ceb4d030e0fa9dfee33454d11cd9152e10d7b814d8cd5245f8976` |
| `F_HANDOFF.md` | `474075b3b6c307e6cc09b4e42c08fcc2957fbb3ae5c9c387588a8578cc32bcf6` |
| `README.md` | `2277cba7a29ef2dc1e27c0c8bd0e18b5216b225fa69a00621cf3ed72b4b0c3bc` |
| `RESUME.md` | `52ac49937e0711d14006d36828f81d0560e040b968044ee6ea359360e106c382` |

The machine-readable [review receipt](FINAL_SEMANTIC_REVIEW.json) binds these bytes, every local Markdown target and the retained evidence used for the review. Its SHA-256 is `77e3ae823fcf985aae19b632325e1d3827cc6d77382c6c9e8d38b4d8927fc5d4`.

## Findings by scope

| Area | Finding |
|---|---|
| Local gains and adoption | All four documents preserve the hot-transaction candidate scope and the disjoint/other adverse observations. They withhold general default promotion and introduce no automatic mode. Three observed repeats are descriptive evidence, not a confidence interval, open-arrival SLO or universal engine claim. |
| Compared paths | C2 ratios are matching-condition/pass/repeat comparisons. Absolute medians are distinguished from paired-ratio medians. Scalar pure-write has no fabricated read role. Fixed adjacent shard pairs do not stand for arbitrary overlapping transactions; transaction reads retain their actual write guards. |
| Build identities | The original normal C1, three-control normal C2, original callback diagnostic, scheduler diagnostic, older CI profile and F8 integration build are kept separate. Original diagnostic `candidate` means C1; scheduler `candidate` means C2. No diagnostic/census/CI number is presented as the normal C2 treatment effect. |
| Source mechanism | C1 reuses owned Change slots and retains necessary deleted-record storage. C2 reverses only the two normal releases. Source ordering removes the stated same-predecessor acquisition/release window; the documents do not claim a measured count of second waits, parks, wakes or cache transfers. Point writers and partially overlapping transactions can still cause waits. |
| Error and lifetime contract | All guards and their container precede successful-path synchronous old-value destruction. Callback panic, commit error and unwind retain their previous RAII behavior; staged-error destruction is not claimed to have moved out of locks. The accepted P7 rejected-candidate Drop fix remains intact. Durable's final health-check-before-rejected-Drop window is explicitly retained, with no new persistence or physical-power-loss guarantee. |
| Native versus bytes | Native update/transaction construction remains in the locked callback. The separate byte adapter constructs owned payload before insert, and its API cost still includes the copy and returned-old-value destruction. The text does not generalize byte placement to native callbacks. Fixture preparation, histogram output and final allocation-census Drop windows are stated separately. |
| Kevy comparison | Borrowed `get_with`, public bytes SET, differing hash/shard maps, native ownership limitations and durable transaction differences remain explicit. Synchronous per-key payload drain does not certify detached empty-table/final-background reclamation. TTL profiles retain inclusive ancestry, live-return mix differences and maintenance-thread ownership; no speculative Kevy change is presented as implemented or measured. |
| CPU and scheduler interpretation | The corrected CPU/wall sentence describes higher average parallel CPU utilization alongside lower cumulative CPU and elapsed for fixed work. Pre/post sampling is not renamed pure lock wait/Drop. Joint samples are not reconstructed by summing marginal percentiles. Scheduler counters span distinct accounting windows and overlapping worker intervals; no precise blocked residual or per-tail attribution is claimed. |
| F8 receiver | F7's combined patch and the F8-only reverse-release patch are distinct. F8's equivalent capacity predicate is not treated as equal source/ELF bytes. The 61 ordinary + 2 doc and four release-test gate is correctly a port correctness result; the ignored crash child entries are not counted as extra successes. F8 receives no unmeasured C2 performance identity. |
| Historical gap | The attempted but unavailable job 164 remains unknown, not an engine success or failure. The 164 nonexclusive prefix records remain ineligible for causal adoption; the 117 locked suffix records are separate and have only one throughput repeat. No missing pair is fabricated and no old job is scheduled for replay. |
| Preservation | C1/C2 compact restoration and diagnostic tar restoration are described as evidence preservation, not new measurement. The actual diagnostic receipts bind 39 and 21 original files, unchanged script/source identities and exact restored bytes. The manifest's otherwise unconstrained metadata is explicitly bound only at archiving time. |

## One publication-state correction

The initial `RESUME.md` said the final completion commit was already linked in issue #33's latest header and PR #53. Read-only GitHub checks found issue #33 still headed by P7, while #53 was draft/open/unmerged at `c77ee67278f170c1ff49c27ae5b2bc35b46633be` with the earlier pending-timing description. The reviewer reported this before any correction.

The root author changed the final sentence to the neutral instruction, “For the published fixed checkpoint, consult …”. This resolves the premature assertion without inventing a completion SHA. Actual final publication and F delivery remain the root's subsequent task; this review does not claim they happened. The compact [remote status record](FINAL_REVIEW_REMOTE_STATUS.json) retains the read-only observation and the valid fixed F8 commit object.

## Paths and actual archive receipts

All **64 local Markdown link occurrences** in the four documents resolve to existing files and are not excluded by the repository's ignore rules. All **three external destinations** were read successfully: issue #33, Draft PR #53, and fixed F8 commit `cb6b816923bd6f074599e7eda7afed3dea2df7d5`. This is a local artifact/link review; publication of the final local bytes is a separate final step.

The root executed the two diagnostic archive round-trips after reviewing the corrected archiver. This reviewer only read their small receipts:

| Receipt | Files | SHA-256 |
|---|---:|---|
| `results/phases-archive/ROUNDTRIP_CHECK.json` | 39 | `210f7876fe1fd59a7e892246dcd6c28dd67594e7cc8a20f53bcefa581044b83e` |
| `results/scheduler-archive/ROUNDTRIP_CHECK.json` | 21 | `dc9f6a855b7271d074a9222e6b7cfa34729c855495f85bf5dd2b026f68044c93` |

Both report `passed`, unchanged protected inputs, and exact original/restored bytes under corrected archiver `df607f03393f692dcae0f14d753c61deb4fa0591d532ebb3a077b386c641ea58`. The [archive review](DIAGNOSTIC_ARCHIVE_REVIEW.md) now records the transition from the earlier static review to these actual preservation receipts. No repeat archive or benchmark was needed for this final semantic review.
