# PR #158 — capability isolation research, 2026-12-11

This is a recoverable research checkpoint, **not production adoption or final
performance acceptance**. The frozen research packaging baseline is
`76ecbc09c99e163e382a03a8c08348743f068c51`; this evidence tree is prepared on
publication parent `fca666f89ec3671be342f79932b3b25ea075fd1c`. Every existing
production, test, CI and documentation Git blob from that publication parent is
preserved, including its newly published TimeSeries feature closure, CI and
supporting evidence. Only the self-excluding source manifest gains the five new
checkpoint files. Earlier independently published fixes, including metadata
unwind restoration in `312645e8`, remain inherited. No new PR or merge is made.

## Completed observations and remaining regressions

The original Native harness completed a separately declared **270-cell shared
environment diagnostic**, with five blocks, nine workloads and six roles. All
270 raw rows, their frozen plan/order, original summaries, all five metrics and
an independent recalculation are retained. The independent analysis matches all
81 predeclared contrasts. Throughput, whole-batch P99, process CPU/command, RSS
and PSS all remain visible, including adverse blocks.

This diagnostic establishes no cross-continuation exclusive-host window. Its
exact-ELF A/A aliases still show mixed50 throughput +6.552% in all five paired
blocks. A/A therefore cannot be used as proof of source causality, as a universal
noise bound, or as a percentage to subtract from another result. Same-source
build-context controls likewise do not identify an ASLR, scheduler, code-layout,
cache or external-work cause.

Severe regressions remain open. Against the recorded main, core-default NX
throughput is -22.793% and hash50 -25.874% in paired medians; both regress in all
five blocks. NX CPU/command is +29.905% and hash50 +36.077%. With the same Dispatch
source/path, the unused full core feature union has SET throughput -21.452%, CPU
+26.954% and batch P99 +39.535%, all adverse in five blocks. Full-union RSS/PSS
also increase for every workload/block. These are preserved observations, not
accepted causal effect sizes. Favorable list cases and any candidate gains do
not cancel these regressions. Disabling a feature is not an accepted remedy.

The original runner did not retain temporary histogram bins or raw before/after
OS process-clock samples. P99 is closed-loop whole-batch latency, not per-command
or open-loop latency. Native CPU/RSS/PSS include the driver. Historical frozen
main/core/Dispatch builds are explicitly identified; this is not current-head,
TCP, EmbeddedCommands, Write/Sync or final global acceptance.

## Correctness records retained

| Area | Actual recorded result | Qualification |
| --- | --- | --- |
| JSON compile closure | Six cohorts: default parent/candidate each 117 library + 2 embedded + 2 selected TCP; reduced, JSON-only, Search and unified-core feature combinations retain their exact filtered rosters and outcomes | Full/no-feature behavior, shared Native core feature union and corrected MULTI protocol oracle are retained; an offline reviewer's initial abbreviated-diff assertion failure is preserved separately from project failures. |
| Search opaque admission | Reduced parent: 1 pass / 12 expected counterexamples. Candidate: reduced 156 pass / 2 ignored crash helpers; default 13; JSON 13; public 2; all-features 227 pass / 2 helpers; minimal 82 | The ignored subprocess helpers are invoked by passing process-kill parent tests. This does not mean 158 or 229 ordinary tests all ran. Type-fix build failure, the wrong universal-64-key oracle, its backend-specific correction and a lost build session remain preserved. |
| Search epoch experiment | Corrected parent 2/2; naive retry candidate 0/2 with both required counterexamples | The naive candidate changes publication/physical-state/WAL behavior after controlled interleaving and remains rejected. This is controlled Memory/Write/Sync evidence, not arbitrary scheduling or power-loss proof. |
| Fixed Lua BOOTSTRAP cache | Service parent 115 library, candidate 117; each 3 TCP + 6 Lua runtime. Same candidate owner-resource rerun observed encoded bytes = retained Vec capacity = 4238 | The separate omnilua run executed 83 tests: 82 pass and the inherited bit32 roster failure. All original 80 outcomes matched the borrowed-argument comparison, and the three new bounded-dump tests passed. The first private type error and offline reviewer correction are preserved. The cache candidate has no release-performance acceptance. |
| Native singleton unchanged-usage proof | Parent and candidate each 255 pass / 2 pre-existing ignored crash helpers / 0 filtered | Actual frozen-source all-features O0 with debug assertions; the new accounting oracle executed in both. Source and actual-evidence peers are retained. No throughput claim follows. |
| Lazy Lua owners | Corrected parent 119 library, candidate 123; each 6 Lua runtime + 8 EmbeddedCommands + 2 selected TCP tests | Both completed actual cohorts and all 12 allocation-observer runs are retained. The original cjson oracle error is retained. Candidate private2 failed in the linker with Bus error; about 142 MiB free was observed afterward, but no explicit ENOSPC diagnosis exists and the cause is undetermined. Same-source private3 then completed. |

Correctness gates use O0/debug assertions unless their own records explicitly
say otherwise. Library/test artifact hashes, actual Cargo feature/profile
records, exact source trees, test lists/logs, links and archive receipts are
retained. ELF files themselves are excluded. Lossless local ELF archive receipts
identify the binaries actually tested; their inclusion here does not promise
that a historical transient binary remains remotely downloadable.

The Lua allocation observer counts main-thread calls and requested bytes for
`alloc`, `alloc_zeroed`, `realloc` and `dealloc` within explicitly selected
phases, and reports phase/cumulative net requested bytes. It excludes store
creation/destruction, other threads, and unmeasured phases. Its net is not live
heap, a transient peak, a leak measurement, allocator usable size or RSS. The 12
runs are finite fresh-process observations, not a memory-budget proof or release
timing panel. The earlier unpublished checkpoint draft overstated this scope;
its upload receipt and the explicit description correction are preserved. No
raw allocation result changed. Correctness success and these observations do
not establish the requested global Pareto optimum.

## Source recovery and unadopted candidates

`candidates.bundle` contains seven explicitly named research refs, described in
`archive.json` and the retained bundle receipt: Native singleton proof, JSON
closure, Search opaque admission, the rejected naive Search epoch experiment,
BOOTSTRAP cache, Lua owners and the archived Cluster worker guard pair.
It requires existing repository history at `bc757d4a`, `e4a40e4b`, `4893c2ae` and
the research packaging baseline `76ecbc09`. Verify the bundle in a repository containing
those ancestors before fetching its refs. Recovery is not adoption of any ref.

The archived Cluster pair is reconstructed on the `76ecbc09` research baseline, keeping
all other parent paths unchanged. Its common parent is
`ccb2dd677284ff58eadacd87a2c44564b16b3fe8`, and its guard candidate is
`9996e6126bf881b11c1b3f47866b8c152b75a4d4`. Its exact-four-red/two-green parent
prediction and six-green candidate prediction are source hypotheses in this
checkpoint; its archived queue has not run here and does not validate the newer
`fca666f89` full-feature source. The independent static peer,
unexecuted old queue with its cleanup defect, versioned helper/queue correction,
and normal three-/four-node Cluster gate contract remain available. Static peer
does not substitute for runtime abort/timeout or normal Cluster evidence.

The core13 series remains a historical research candidate, not a required or
accepted production bundle. The source packets are kept independently so that
single changes can be compared and integrated against the actual current PR
without forcing unrelated candidate dependencies.

## Archive contract

`evidence.tar.gz` contains only the exact UTF-8 files indexed in `files.json`.
That index records each member's SHA256 and byte length. `archive.json` records
the tarball and candidate-bundle identities. The preparation script and explicit
selection/exclusion inventory are included. Tar entries are regular files with
fixed timestamps and modes; no executable, compressed ELF, reference binary,
database image or build cache is present.

This checkpoint intentionally excludes the ongoing Native feature-closure
00–05 build logs and unfinished new source candidates. Old adverse observations,
failed oracles, compiler/linker failures, interruptions and offline-analysis
mistakes are retained with their original boundaries. No result is silently
relabeled as a pass, and no performance sample is dropped because it is adverse.

Full-build unused and active capability efficiency, current-main/current-PR
matched-contract TCP and embedded paths, persistence and shutdown guarantees,
large objects, runtime resources and final performance/correctness review remain
unfinished. No final PR completion, merge, feature-removal win or production
performance acceptance is claimed by this checkpoint.
