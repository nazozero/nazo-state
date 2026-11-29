# #42 report contract and conclusion review

Reviewer: `/root/direct_native`. Report author: `/root`. I did not author the
overall report, native harness, grouped-Swiss engine, census or their matrix
drivers. I authored direct-native, the external harness, the C3 native shard
runner, and the independent native/census result auditors. This is a non-author
review of the **report's contracts and interpretation**, not another independent
certification of those implementations or a repetition of numerical audits.

Initial reviewed report SHA-256:
`e8b3cd5313775ca4b0400c1686347536019f31394babc9bc24d3f37943a00f51`.

Report accepted after the four contract corrections, before the final P metadata refresh:
`584cec4e2368664c130d1178a9e4c76ead33e0781a62c2e01178e23162bff95f`.

**Final accepted report SHA-256:**
`d41cf1c3140b50891442387084622e2b2626bdad2dc2b2848253dfb051864b37`.

**Accepted after the four corrections below. No remaining contract or
interpretation blocker was found in the reviewed report.** No engine change,
new matrix, rerun or broader testing was requested by this review.

The final delta review confirmed the precise two-library/four-harness CI scopes,
the source-inference versus measured-movement distinction, the explicitly
noncausal cross-campaign wording, and the completed recovery state. The updated
RESUME SHA-256 is `06aa5896f1675db4fcf49a422277b741eef728c079d0a6770eb0cbd6ce17a817`;
README is `24ae181bd6b3e0b7dac21c123576a15144b6b13cfaea1b69aa7e68ba74a111c4`.
The linked CI success receipt identifies all three completed workflows at
`578108ef5a2008dea6d6f98b6b4678d80290cb2b`; this review checked that local receipt
and workflow scope, not a second live query of GitHub Actions.

## Final P recovery metadata delta — accepted

The last delta changes only report section 2's inherited P metadata and the
README's P recovery entry. I compared the two-file Git diff and read P's fixed
`RESUME.md` and `REPORT.zh_CN.md` at
`2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`. That final recovery checkpoint keeps
R5 data at `98466791c8bf957151604f7786b564a4ac48e89e` and measured implementation
at `64a6e84822312dd063ddc85bf4a1267eb6d156f1`; the report preserves both identities.

P's final report explicitly classifies 26,544 and 8,532 as summary cells that
include null values and repetition counts. Its respective decompositions are
22,428 numeric + 3,780 null + 336 repetition cells, and 7,164 + 1,260 + 108.
The new #42 wording inherits this correction and does not claim that all those
cells are numeric comparisons. This was a fixed-document metadata check, not
a fresh P measurement or numerical campaign audit.

No #42 result table, algorithm, measured source, experiment contract or selection
conclusion changes in this delta. The final report hash above remains accepted.
The latest README SHA-256 is
`1b72ff3ddf36e40d116e0492edb8e549c972edc64043b050701bcc66a9caa56a`;
the earlier README hash recorded above remains the prior review snapshot.

## Corrections requested and resolved

1. **State the CI gates per job.** Section 9's shared “crate/harness ...
   fmt, strict Clippy, debug/release tests” can imply that every harness has
   those test jobs. The actual `research-issue42.yml` runs all four gates for
   direct-native and grouped-swiss; its four harness jobs run fmt and strict
   Clippy. Separate author semantic-smoke/test receipts remain separate.
   Report exactly those configured scopes; adding new tests is not required.
2. **Do not turn native movement reasoning into a measured byte count.** In
   section 8, replace the unqualified statement that direct/grouped “体积与移动
   反而较大” with the observed larger footprint/lifecycle time in this inline
   trace, plus the source-level explanation that these growth paths move
   native Records. The census does not accumulate moved-byte, instruction or
   cache-traffic counters. The introductory “可能增加移动” and section 10's
   unmeasured TARGET/2 warning already use the correct distinction.
3. **Bring the recovery entry up to date before publishing the checkpoint.**
   The inspected `RESUME.md` still labels external/lifetime work in progress
   and says “Next: finish” the already completed C2/C3 matrices. Section 11
   promises a current recovery entry. Update it to the completed campaign and
   review boundaries so a resumed worker does not infer permission to rerun.
4. **Tighten the cross-campaign causal wording.** Section 7 already labels the
   Baseline256 extension as a later campaign. Its later “256 shards 改善...”
   sentence should say that the appended batch observed higher medians in
   the named configurations, without attributing the entire difference to
   shard count. Native hash placement, scheduling and time interval differ.
   This is a wording correction, not a rejection of the retained observations.

## Boundaries accepted on source and evidence review

### Overall decision and the existing Baseline control

The leading conclusion expressly rejects a general winner over Baseline and
Kevy. The report preserves mature Baseline as the ordinary-path starting point,
keeps all candidate regressions visible and does not manufacture a weighted
overall score from unrelated favorable cells. Removing an actual builder call
is separated from an observed reduction in elapsed work; the arena ordinary-read
regression is retained. The narrow positive-hint improvement is scoped to C1's
Box/Arena controls, with construction/first resolution charged separately.

Baseline's original public constructor does default to 256 shards. C2's 16-shard
configuration is explicitly identified as a matched-guard control. C3 does not
rerun Baseline16 or alter the engine: it adds fixed shard configurations using
the original native ELF, and its sparse cycle pays a complete `sweep(S)`.
The aS+bN/S+c model is correctly a balanced-occupancy cost sketch, not a
hardware lower bound or a fitted proof of an optimum. The unchanged-default
byte control is selected as 256 in advance, rather than copied from the native
configuration with the most favorable result. Cross-campaign C2/C3 comparisons
are explicitly exploratory; the final wording also disclaims attribution of
the whole cross-campaign difference to shard count.

### Native, byte and Kevy contracts

The native experiment uses u64 key/value state and complete public operations,
including owned remove/insert and declared-key transactions. The report states
that Baseline renewal is scalar-copy update, so it does not infer a native
non-Clone TTL-only renewal result. Non-Clone/!Unpin correctness and larger-value
lifecycle are separate semantic/census evidence, not effects measured by u64
point-read rows.

The byte adapters use ordinary Baseline read, candidate `read_direct`, and
Kevy's pinned public `get_with`/`set`; the Kevy reference passes the requested
shard count and disables background reaping through manual maintenance. All
overwrite paths pay a copy into owned storage; the native adapters also destroy
the returned old Vec before their measured call returns. This is not a separate
proof of arbitrary Kevy native-owner lifetime equivalence.
The report limits equivalence to borrowed-byte reads and byte overwrites, with
live-TTL reads that do not intentionally expire. It does not equate Kevy with
native owning-return, cross-key transactions, exact reclamation or synchronous
persistence. The latter are not established by the memory-only matrices.

The complete input/state oracle uses unique embedded key indices, the byte-1
marker, per-worker read/write/trace predictions and full final byte comparisons.
The report correctly says endpoint read checksums alone are insufficient for
arbitrary correctness. All independently seeded native hash placements and
Kevy's own routing remain part of the public implementation comparison.

### Timing, resource and lifecycle interpretation

Throughput has no per-operation clocks. Tail measurements are a separate
closed-loop pass, with explicit sample admission and nearest-rank aggregates;
the report does not derive latency from inverse throughput or pool different
repeats. Per-run worker pooling remains a different, declared operation. Raw
latency vectors were not archived, so their exact quantiles cannot now be
reconstructed from aggregate receipts; that limit is explicitly retained.

The lifecycle table uses plain runs with the same real Native wrapper,
constructor/Drop counters and identity checks. It sums each run's five paid
action phases before taking the three-run median, excluding inter-phase
observation/validation. It is therefore not the unwrapped u64 benchmark or
whole-process wall time. Counted values are one-run allocator diagnostics,
not timings mixed into that plain distribution.

The 25/25 requested/usable returns to each process's baseline were independently
verified. The report does not claim that RSS also returns or that allocator
requested, GNU usable, container capacity and process footprint are equivalent.
It preserves the Linux GNU/System/no-interposition premise and excludes hidden
realloc overlap, direct libc allocations and allocator-retained pages. Native
payload validation is accurately stated as five full-byte endpoint samples and
all removed identities; no all-payload-byte validation is invented for census.

### History, inheritance and unimplemented work

The two post-measurement changes to old `lib.rs` reexports were inspected in
commit `578108ef5a2008dea6d6f98b6b4678d80290cb2b`: they only change formatting.
The report correctly binds historical experiments to the earlier Git source
bytes and actual ELF, and does not silently bless current formatted bytes as
the measured source. Strict historical-checker rejection after formatting is
expected; recovering the frozen source must preserve the archived evidence.

P/Q/I are inherited as fixed, separately attributed results. The report
distinguishes the C1-time snapshot from later completed P R5/Q R3 evidence,
does not claim to have rerun or independently recalculated their matrices,
and retains fixed-participant, O(P) writer, O(SP) metadata and mixed-reader
costs. Their workload medians and hardware admission are not merged into #42.
This review checks that local inheritance contract; it is not a new independent
numerical audit of P/Q or a claim that no newer external publication can exist.

Source-envelope transport and TARGET/2 replacement-leaf reservation remain
explicitly unimplemented/unmeasured. The latter can change allocation tiers,
local rehashes and native movement while preserving the existing logical gate
and reserve-before-WAL ordering. The report correctly requires a paid complete
lifecycle comparison rather than calling a potential footprint reduction a win.

No physical exclusivity, topology/NUMA admission, PMU count or service-arrival
latency claim is added. The finite research package is declared complete while
the performance goal stays open; no main merge is represented as authorized by
this internal review.
