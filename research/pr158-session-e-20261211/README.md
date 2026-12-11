# PR #158, session E: JSON, Search and Vector

Research began from main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e` and PR head
`3207c15d75d926846fde6d3e368d4de81a4dca3d`. Session A owns integration.
Session E publishes independent branches and coordinates in
[PR #158](https://github.com/nazozero/nazo-state/pull/158); it does not merge main
or move the PR integration branch. Every listed source change is an experimental
candidate until its specific correctness and end-to-end evidence supports it.

## Independent source changes

| Candidate | Published source | Mechanism and remaining tradeoff |
| --- | --- | --- |
| Search KNN prefix | `1395340ae7d4c9235f27a489a42c68c9feec4766` | Borrow scored document references, partition to K, then sort that prefix. Preserve distance/order/key comparison, document-level minima, filtering, ANN expansion and K=0 errors. Near-N K is a required negative control. |
| JSON read selection | `7f65b24ea6a9fffc1456b3972470570995577a36` | Read selectors retain exact escaped-pointer length budgets without constructing a second set of pointer strings. Write selectors still construct strings. Parsing and upstream JSONPath location costs remain. |
| Vector row borrowing | `6b5c298a979587d078bf95f0b7fe62221c20964a` | Exact TRUTH traversal passes the row already decoded for ranking into collection. ANN still decodes once; arithmetic, filters, epsilon, output attributes and storage formats stay unchanged. |
| Search refresh boundary | `82be0d914b1e0bc52fde85115092fc92d6e21d09` | Recover A's exact `366d55` body split: storage visitation completes before a non-generic, non-inlined apply helper. No claim that the extra call or code layout is free. |
| Destination maintenance | `980f176d337763bd96ca234cf4277861bbc2fdb0` | Four arbitrary destination replacement entry points use the existing indexed transaction boundary. Raw restore/expiry/replay contracts remain separate. |
| JSON/Search closure | `393594989443cff933cd15f32743ec270824f2c1` | Independent service features, Search implying JSON, opaque catalog ownership and final-guard admission when Search is absent. Includes the destination repair. Reduced compatibility is conservative for documents under an undecodable catalog. |

`publications-v*.json` retain local-commit to remote-commit mappings. Publishing
through the Git objects API changes author/date metadata and therefore commit
IDs; every resulting remote tree was checked against the complete local tree,
and the branch ref was read again after publication.

## Actual evidence available before the paired CI study

The local host was `d7f43e50b1ae`, boot ID
`29a10096-6f0d-4dba-89ad-39eec85e9696`. Its heavy compilation/performance lock is
`/workspace/scratch/pr158-coordination/heavy.lock`. E's baseline correctness
build used Rust 1.100.0, all core features, O0 and debug 0. These are correctness
observations and are not release performance measurements.

The frozen parent ran 49 Search, 13 JSON and 4 Vector tests successfully.
The combined three-algorithm tree then ran 54 Search, 16 JSON and 4 Vector
tests successfully: **74/74**. This combined local gate does not substitute for
independent source attribution. The saved candidate test ELF SHA256 is
`7ad498a49f4490c695ec61c9b9d84f058e8802c1fd01817925d8769953d1764b`.
The earlier parent ELF hash is recorded in its receipt, but its mutable Cargo
output pathname was later overwritten; no current parent binary is asserted
from that old pathname.

Each of the three independent algorithm branches also completed GitHub
Actions correctness and release-correctness successfully, including workspace
all-feature tests and the existing ThinLTO fault gates. Refresh completed the
same two jobs successfully. The push workflow skipped optimized-correctness
and native-service by its existing conditions; these results do not imply
macOS or Windows execution.

| Candidate | GitHub Actions run |
| --- | --- |
| KNN | [48754275595](https://github.com/nazozero/nazo-state/actions/runs/48754275595) |
| JSON | [48754325995](https://github.com/nazozero/nazo-state/actions/runs/48754325995) |
| Vector | [48754376238](https://github.com/nazozero/nazo-state/actions/runs/48754376238) |
| Refresh | [48756614715](https://github.com/nazozero/nazo-state/actions/runs/48756614715) |

B provided a clean full-capability O3/LTO-off/debug-0/CGU-128 parent build.
E linked all three initial drivers to its frozen dependency copies and ran
**23/23** small preflight cases successfully in 1.09 seconds at nice 19. The
one-millisecond intervals tested result validation and reporting only. They
cover Native KNN/JSON/Vector, EmbeddedCommands and TCP, plus JSON Write/Sync
readback in the same open store. They do not establish persistence recovery or
performance. Vector's dense and sparse preflights exercised 22 untimed
filter/epsilon/error checks.

### A physical projection counterexample, with its limits

An eight-command parent TCP probe replaced an indexed Hash with a string through
MSETEX and received an empty later FT.SEARCH. It **did not** reproduce a stale
query response. A later public-API oracle inspected committed FD rows directly:
both direct and EXEC tests failed on the parent because the document projection
remained after replacement. That 32-millisecond run stopped at Memory/Hash/
MSETEX in each test; it did not reach later JSON, other commands, Write or Sync.
No failure is claimed for unexecuted combinations.

Destination's first CI attempt compiled the release and passed its existing
fault gates, but Clippy stopped the new test at a complex return type. A local
type alias fixed it without suppressing the lint. The next run, [48758663301](https://github.com/nazozero/nazo-state/actions/runs/48758663301),
completed successfully. Both new direct/EXEC destination oracles actually passed
in the original job log, including their internal Memory/Write/Sync and Hash/JSON
loops. The existing release-correctness fault gates also passed.

Closure's first two correctness jobs stopped at an obsolete internal wrapper,
a redundant binding, then a constant assertion in a newly reached protocol
test. These failures are retained. The corrected compile-time assertion keeps
the Search-implies-JSON requirement. Explicit reduced native, JSON-off/Search-off
and JSON-without-Search CI gates have now been added because the inherited test
selection did not execute the standalone capability test files when reduced.
The next job stopped while compiling the core default-plus-persistence tests:
existing overlap tests called helpers excluded by the now-reduced feature set.
The original error is retained; later workspace and new reduced gates were skipped.
These gates and cross-process full/reduced/full handoff remain pending. A also
identified raw-API feature-union tracking and Staged List callback admission
boundaries; follow-up implementations and shared oracles are in progress.

## Measurement contract

`README-ci.md` describes the single-runner paired study. Its declaration fixes
source SHAs, trees, compiler/profile/features, all cases, order, A/A validity
thresholds and time budgets before any measurement. Every executable and its
dependency closure is frozen before another candidate is compiled. A/A alias
bias is never subtracted, failed samples are retained, and an invalid A/A gate
stops subsequent A/B work.

Native drivers compare complete results with independent data models. Service
plans verify exact RESP bytes. Reported CPU scope is explicit: TCP server cost
and load-generator cost are separate; Native/Embedded cost includes the driver.
P99 is recomputed from bounded raw histogram buckets. RSS and PSS are snapshots
before post-run checks and teardown. Driver buffers and allocator-retained pages
are disclosed; memory figures are not intrinsic object sizes.

`tcp_pipeline_driver.rs` additionally supports 1/8 clients and P1/P16 with a
read-only fixed query cycle. It is prepared and format-checked but is not part
of the first study and has not yet been compiled or run. Its latency begins
before a whole batch write and ends after each response is read and verified;
this includes pipeline queueing and does not measure open-loop arrivals.

The cross-node oracle starts three real local primaries. FLAT compares an
independent FP32 document-minimum model with the actual local distance/sequence/
key cutoff followed by the coordinator's distance/key cutoff. ANN checks
returned fields, repeated observations and parent/candidate equivalence without
claiming exact recall. Memory mode is selected by omitting durable positional
arguments, as required by the current server CLI. The fixture is prepared;
actual cross-node results must come from its retained run manifest.

## Inherited work and exclusions

The prior capability archive and current source were checked before porting.
The rejected epoch-deferral shortcut remains rejected: its parent/candidate
counterexamples must not be erased. The prior mixed50 A/A drift was not used as
a correction factor. Old JSON, aggregation and cross-node matrices retain their
original commit identities and are not relabeled as new-head tests.

This directory contains the reproducible harness and small receipts. Temporary
ELFs, Cargo caches, stored datasets and broad old research archives are not copied
into this new evidence set. Performance numbers will be added only after the
declared experiment has actually executed and its controls have been examined.
