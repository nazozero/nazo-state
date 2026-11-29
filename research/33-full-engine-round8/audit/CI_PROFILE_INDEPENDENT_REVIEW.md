# Independent review of the existing CI CPU-profile analysis

## Decision

**Passed for the stated source-bound, observational user-CPU hotspot use, with
two scope clarifications applied after coordinator approval.** No incorrect
sample count, reported percentage transcription, source identity or TTL
live-return arithmetic was found. The profiles do not admit a retirement-patch
gain, a complete-lifecycle comparison, an off-CPU delay estimate or a causal
P99/P99.9 decomposition.

This reviewer authored the earlier Kevy source comparison and independent
allocation census, but did not author `CI_PROFILE_REVIEW.md` or its analysis
script. The independent count checker does not import that script. This is an
internal independent review, not external certification. No benchmark, build or
new profiling run was performed. Static/numeric parsing used CPU 0 and the
common timing flock.

The evidence consists of the original artifact ZIP, six original decoded stack
files, the retained text reports and benchmark records, newly fetched GitHub
commit/tree/run metadata, local source bytes and newly fetched pinned Kevy
source text. Supporting files are:

- [check_ci_profile_independent.py](check_ci_profile_independent.py).
- [ci-profile-independent-checks.json](ci-profile-independent-checks.json).
- [ci-profile-independent-source.json](ci-profile-independent-source.json).
- [ci-profile-independent-kevy.json](ci-profile-independent-kevy.json).
- [original-artifact.zip](ci-profile/original-artifact.zip), retained unchanged
  at 254,600 bytes and SHA-256
  `bc432035ac0f4b3dc002e3e4e7082e0ce32721b743fc44b674a566b3315a196b`.

Keeping this small compressed original makes the full stack counts reproducible
without relying on temporary extracted files or the Actions artifact's limited
retention. The checker reads the retained ZIP directly.

## Source and artifact binding

Fresh primary-source reads independently confirmed:

| Identity | Verified value |
|---|---|
| Actions run | [46284186946](https://github.com/nazozero/nazo-state/actions/runs/46284186946), `pull_request`, completed successfully |
| Run's recorded PR head | `68c0777e523d7790cf0be2b379184b6be9d8baa6` |
| Actual sampled checkout | [26551afca0d4469de5e26daff9cd1bd662ca62d1](https://github.com/nazozero/nazo-state/commit/26551afca0d4469de5e26daff9cd1bd662ca62d1) |
| Immutable tree | `382cf7c5e9e2df6746b9b0729fe4a1c69194897f`, recursive tree response not truncated |
| Merge parents | F `ac8f72426d1563c524b933df5c50b9980f461033` and head `68c0777e523d7790cf0be2b379184b6be9d8baa6` |
| Candidate `src/store.rs` | SHA-256 `df582df8ad5d5e9d7067ce7f709736d3406cef93131e7239bc74002b01f9613b` |

The reviewer recomputed Git blob SHA-1, SHA-256 and size for all 22 claimed local
source/manifest/workflow files and matched them to the independently retrieved
immutable tree. All six benchmark records identify the merge checkout, report
`source_dirty=false`, and agree with the retained environment receipt. The
run's `head_sha` is the relevant historical head; the current pull-request
object nested in a later API response can name a newer head and must not replace
the run's recorded value.

The upstream contents at Kevy commit
`e756b61f68c90f889757914eed4ebe608e1ea0dd` were separately fetched for
`store_glue.rs` and `aof.rs`. Their text matches the local 7.0.0 package byte for
byte; recomputed Git blob hashes are respectively
`b461c6e952da8d6ec143b498c6c3453608e31ef1` and
`418fcd97fbb7bc2dcf8c218b5f60964cc1991839`.

The artifact hash, source identity, Rust/LLVM version, frame-pointer flags and
recorded binary hash/build ID support the report's provenance claims. The ZIP
does not contain the profile ELF, however. Its recorded SHA
`9dc45317b425fcd51ff5be9a6bf859bc89c5093ca47462fdb3fb082a04121a3f`
and GNU build ID remain receipts; this review did not independently re-symbolize
that executable. The report correctly says so.

The environment reports four visible logical CPUs and topology of two cores
with two threads each. The processor model string's “80-Core” text is not the
usable guest CPU count. Two workers were configured, but their placement on
distinct physical cores was not established by affinity.

## Independent numeric checks

The original ZIP's decoded sample members match their recorded hashes. The
retained report, benchmark, command and status files match the original
artifact bytes. All decoded samples identify `cpu-clock:u` and contain at least
two frames. The independently parsed sample counts are:

| Case | Original stack samples | Claimed count | Result |
|---|---:|---:|---|
| Nazo read | 1,185 | 1,185 | Pass |
| Nazo write | 1,184 | 1,184 | Pass |
| Nazo churn | 1,188 | 1,188 | Pass |
| Kevy read | 1,187 | 1,187 | Pass |
| Kevy write | 1,179 | 1,179 | Pass |
| Kevy churn | 1,083 | 1,083 | Pass |
| Total | 7,006 | 7,006 | Pass |

All **88 retained exclusive top rows** were independently parsed from the
original report text and compared with the analysis's transcription. The main
quoted percentages and their source branches match. Examples include Nazo
read's 71.90% row and separate 12.66%/7.34% hashing rows, Nazo write's
47.55% mutate and 18.50%/4.48% free/allocation rows, Kevy read's
40.44%/29.40%/24.18% principal rows, and Kevy churn's 2.68% exclusive
`deadline_frame` row.

This verifies **transcription of sample-period-weighted report percentages**,
not a fresh period-weight computation from `samples.txt`: the decoded fields
do not contain sample periods. The independently recomputed raw counts are a
different quantity. For example, 219 free plus 53 malloc samples yield
272/1,184 = 22.97297% by raw count, while the report's displayed period shares
18.50% + 4.48% sum to 22.98%. The report explicitly calls the latter a reported
sum; this is not a count-arithmetic error.

The additional raw-stack claims also reproduce exactly:

| Claim | Independent result | Interpretation retained |
|---|---:|---|
| Nazo churn clock leaves | 295/1,188 = 24.83165% | Leaf category, not all clock-related code |
| Clock owner: creation of next TTL | 149 | Nearest non-inline owner is `NazoWorker::apply` |
| Clock owner: removed-record liveness | 135 | Nearest owner is `Store::remove` |
| Clock owner: runner timing | 10 | Runner phase ancestry |
| Clock owner: top-level execute | 1 | Execute ancestry; no particular clock call site established |
| Kevy churn `deadline_frame` anywhere | 279/1,083 = 25.76177% | Inclusive stack incidence |
| `deadline_unix_ms` anywhere | 97 | All 97 are inside the 279 frame stacks; none is additional |
| Deadline-frame `realloc` / reserve / grow leaves | 20 / 12 / 10 | Separate leaf observations under that ancestry |
| Kevy churn libc wait/wake leaves | 28 | User-space libc lock machinery |
| Those libc leaves with maintenance ancestry | 16 | Includes 11 wake leaves |
| Kevy churn / Nazo churn maintenance ancestry | 79 / 4 | Separate profiles and path mixtures |
| Kevy churn `cfree` with `live_entry` ancestry | 40 | Lazy-expiry destruction visible in worker paths |
| Kevy ordinary-write `write_contended` leaf | 12 | Slow-path execution, not blocked duration |

The 149 + 135 + 10 + 1 clock partition sums exactly to 295. The report properly
distinguishes inline descendants, inclusive ancestry and exclusive top rows;
it does not add the 97 deadline-lookup stacks to the 279 deadline-frame stacks.
No 25.76% speedup is inferred from the inclusive incidence.

## TTL live-return calculation

The actual payload constructor uses 64 `x` bytes. The live-value consumer adds
the length and the first/last byte, so a live return contributes
`64 + 120 + 120 = 304`. The ordinary read receipts also satisfy
`checksum == successful_operations * 304`, independently supporting this
interpretation. The checksum bound is safely below `u64::MAX` for these counts.
There are no reported measured errors, so a failed SET is not silently removing
returned-value checksums from this calculation.

| Churn case | Checksum | Exact division by 304 | Successful logical operations | Live-return percentage |
|---|---:|---:|---:|---:|
| Nazo | 12,606,789,104 | 41,469,701 | 44,424,896 | 93.347885% → 93.35% |
| Kevy | 1,357,864,944 | 4,466,661 | 9,620,672 | 46.427744% → 46.43% |

Both divisions have remainder zero. These are live GETDEL return counts. They
are not exact expiry counters: the workload is a separate GETDEL followed by
TTL SET, and another thread may intervene between those calls. Equal 20 ms TTL
and uniform closed-loop selection do not equalize the actual live/expired/miss
mixture when engine progress differs. The report states this limitation and
does not use the fractions as per-operation intrinsic expiry costs.

## Mechanism and conclusion boundaries

The source supports the ordinary borrowed-read and owned-overwrite boundaries.
The read callbacks consume borrowed bytes without cloning a payload. Nazo's
adapter constructs its replacement before `insert` and discards the returned
old value after the internal guard has been released. Kevy's public SET holds
its guard during its payload copy and synchronous displaced-value destruction.
This is a source-backed placement difference; the profile cannot supply a gain
estimate for moving that work.

For memory-mode TTL SET, source and observed stacks support actual canonical
deadline-frame preparation without a configured AOF. The frame is prepared
before the later no-AOF check, and the profile contains its allocation, growth,
clock and lookup descendants. A prospective removal still has to preserve
feature-dependent commit side effects. The report correctly presents this as
an investigation target and leaves the upstream comparison binary unchanged.

The following restrictions are material and remain satisfied after the two
clarifications:

- The six paths are point read/write/churn, not transactions. Merely compiling
  the retirement implementation does not make these profiles evidence about
  its transaction hot path, or about C1/C2 versus the full Baseline.
- User-CPU clock sampling has no off-CPU queueing measurement. Kernel futex
  time, scheduler delay and blocked duration cannot be recovered from libc
  user-space wait/wake leaf counts. Their maintenance/allocator ancestry must
  not be relabeled wholesale as shard-RwLock contention.
- Inlined public operations can reside in a runner-named symbol. A large
  runner row is not automatically harness overhead; a consumer row is not a
  measurement of pure arithmetic or a hardware cache-miss count.
- Per-case profile fractions use different sampled CPU denominators. A larger
  fraction does not establish greater nanoseconds per completed operation.
- Recording spans setup/warmup and observed teardown. The samples cannot be
  trimmed to the five measured seconds using the retained decoded fields.
  Around one thousand samples per case locate broad hotspots, without
  fine-grained causal tail estimates or randomized A/B replication.
- Source hashes, affinity descriptions and software samples provide no PMU
  proof of LLC misses, cache-line transfers or memory-bandwidth saturation.

## Approved corrections applied to the source report

The coordinator explicitly approved these two precise changes; they were not
silently substituted for the original analysis. No numerical result changed.

1. **Observed teardown versus complete reclamation.** The duration table now
   says observed setup/teardown, and a paragraph explains that Kevy's detached
   final reclamation need not finish before process exit. The CI adapter lacks
   the fixed-work harness's explicit final payload drain. This closes a
   possible complete-lifecycle overreading while retaining the separately
   proven synchronous old-value destruction of ordinary overwrites.
2. **Zero header times versus omitted decoded timestamps.** The report now
   treats these as separate facts. Choosing `perf script` fields without time
   does not explain zero timestamps in an independently generated
   `perf report --header`. Header time metadata remains uninformative here;
   benchmark receipts independently report elapsed measurement time.

No further factual or numerical correction is required for the report's stated
observational scope. The retained original ZIP, independent checker and exact
source identities make the checks reproducible without launching another
workload or adopting an optimization on the strength of these profiles alone.

## Follow-up wording clarification

During the independent review of the main report draft, the one clock sample
whose nearest non-inline owner is `nazo_state_bench::execute` was narrowed from
“Preload/setup” to “Top-level execute ancestry”. The retained stack does not
identify which clock call inside that top-level execution path produced it.
The coordinator authorized this explanation-only revision. Counts, source
bindings, the original ZIP and the independent checker are unchanged; the
checker is rerun against the same retained ZIP to bind the revised report.
The exact before/after hashes and reversible diff are retained in
[revision evidence](ci-profile/revisions/execute-ancestry-20261129/REVISION.json).
