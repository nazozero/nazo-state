# Zero-generation R2: matched 324-cell Native counterexample experiment

## Fixed source pair

| Role | Published commit | Tree |
| --- | --- | --- |
| Common parent | 6d121a9a23a6c22a926ab6d45cfc436f032bd1bb | 8ba09644135ce7c8bff7fb26f55d60eeed505518 |
| R2 candidate | fc5039d64ac6a72166602a328cf0fb3d010c9654 | 87c015a082c705df0d41c9e73d285b4f5a8aa9ab |

The public candidate is a direct child of the unchanged public common. Root
published it on research/pr158-current-zero-generation-r2 after separate source
review. Its tree matches local immutable content revision
d845e98a69bcbbdaedafbb520e3759067b4c6641. The corresponding local common is
d9799c366735f9db289adb74344092511b505774. Actual CI must independently verify the
public head, tree, direct ancestry, cleanliness and thirteen critical files per
role before compiling.

Both roles remain the same 7b434a-derived independent pair. This is not a d349,
e08, latest-head or PR158 integration. No Accounting, Totals, Lua, worker or
other candidate is combined with this experiment.

Relative to frozen Zero R1, R2 removes only the ordinary `#[inline]` hint on
`borrowed_update_at_generation`; the source manifest updates that file's size
and hash. All other product bodies and seven common oracle bytes remain
unchanged. No `inline(never)` is added. Removal does not guarantee an out-of-line
call or any performance outcome.

## Preserved experiment and reason for R2

This source kit is adapted from the exact current-zero-native-ci-r1 kit whose
receipt is 29087071c414078989cef1cb9b0cd61a9b686e0a314cbe690fdd79cdd2e5f8e6.
The R1 actual run 48844010835, job150191323115, is separate historical evidence.
Its independent review is preserved at
recovery/current-zero-native-ci-r1-independent-actual-review/receipt.json,
SHA256 2bb6115d8469b17c1f6272fad1b39a57dd9d1f3c950a529d112a3d03cd5a872f.

R1's full ordinary SET benefit did not erase repeated PUSH and active-Search
SET adverse outcomes. The R1 review also measured larger full .text while
default ordinary .text was byte-identical. The isolated hint change tests a
possible code-generation interaction. It does not assert that the hint caused
any regression. Typed LPUSH does not traverse the new singleton put path.

All R1 workloads, negative cases, controls, operation denominators, timing,
interleaving, both-parent comparisons, exact-ELF A/A, thresholds and later-stage
declarations are retained. No threshold is loosened and no adverse cell is
removed. Results from different CI hosts must not be pooled as absolute causal
measurements. A matched source effect within each job remains distinct from a
cross-job R1/R2 comparison. A later matched full-service experiment is still
needed; this standalone Native job cannot establish TCP/service performance.

## Exact helper changes

The ordinary and control Rust drivers, both timing runners and summary
programs, offline analyzer, native-pair-gates.py, and owned-process supervisor
are byte-identical to Zero R1. Only a builder description and an execution
schema label change in build.py and ci.py; reversing those labels restores the
whole files byte-for-byte. Every substantive function, correctness condition,
build invocation and performance loop stays unchanged.

The plan changes only its revision label. Source-contract.json changes only
the candidate identity/tree/local revision and the order.rs hash/byte count,
plus its revision label. The parent contract remains exact. Workflow changes
are names, publication paths and candidate ref. Source pins are regenerated
for the fourteen runtime inputs.

The source-only verifier parses ASTs and compares exact bytes/JSON/Git objects;
it never imports or executes a runtime helper. Its first invocation passed.
This packet contains no compiler, test, product or measurement execution.

## Four complete correctness gates

The original serial sequence remains parent and candidate default+fixed-clock,
then parent and candidate all-features. The complete unfiltered Native library
suite is executed once for each gate. O0, debug assertions and overflow checks
enabled, debug0 and CGU256 remain the correctness profile. Actual test artifact
identity, normal Cargo freshness metadata, full listed/executed roster,
unfiltered summary and equal parent/candidate lists are checked.

The seven existing Zero common tests retain their exact names and bodies:

- Physical metadata and global usage.
- Access, WATCH, observer and index epochs.
- Active-listener unwind before value change.
- Timed input and real alarm retirement.
- Schema activation and atomic indexed replacement.
- Catalog publication and invalid-catalog rejection.
- Metadata before catalog and moved-document ownership.

Default-fixed does not compile Search, so all seven names must be explicitly
absent: common_expected=0, common_passed=0. Absence is not a pass.
All-features must actually execute and pass all seven. The exact names are in
plan.json and the unchanged ci.py.

The three existing ACK/kill tests still actually run and must pass in every
gate: concurrent commit acknowledgements, acknowledged journal frames, and
acknowledged renewal/field preservation after the initial deadline. The two
existing child helpers remain explicitly ignored. Neither R1 results nor an
off-feature omission substitutes for an R2 execution.

This is the Zero kit. Accounting's six-common-oracle layout extraction and
`--show-output` adaptation are not included.

## Four fresh normal builds

The same physical source path is checked out serially for both roles and both
feature unions. Core and LinuxIO normal producers must be fresh; actual Rust
verbose invocations and exact normal dependency identities are retained.
Rust1.100.0 compiler commit0ef1bc386059596dada8fb65b50425aab2ea637a,
O3/ThinLTO/debug1/CGU1, normal rlibs and the unchanged driver flags are required.

| Arm | Cargo feature request | Required actual Native features |
| --- | --- | --- |
| default | --features fixed-clock | default, fixed-clock, persistence, probabilistic, replication, timeseries, vector |
| full | --no-default-features --features fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector | fixed-clock, json, key-watch, persistence, probabilistic, replication, search, timeseries, vector |

Default and full effects stay separate. Full has no default marker and
explicitly includes replication. This is the standalone Native feature union;
it does not prove an identical transitive normal full-service Cargo closure.
No service crate is built here. The inherited unused service CGU128
configuration field is not an exercised build profile.

## Unchanged 324-cell panel

There are 162 ordinary Memory cells and 162 full capability Memory cells:

- Ordinary: default/full × GET, SET, failed NX, HASH50, mixed20, mixed50, PUSH,
  queue8, queue8192 × p0/c0/p1 × three blocks.
- Controls: none, LRU, LFU, LRM, unrelated WATCH, observer, matching Search,
  nonmatching Search, nonmatching Search after query × SET/HASH50 × p0/c0/p1
  × three blocks.

p0 and p1 remain hard-linked aliases of the same parent ELF; c0 is the
candidate. All retain64active/resident keys,32-byte values,8-byte keys,
256shards,1500ms,minimum1000batches,seed158,maximum60000ms and timeout120s.
The scalar pipeline16 and existing PUSH/queue counting contracts are
unchanged. Actual affinity, topology and shared-host limitations are recorded;
no whole-host exclusivity is claimed.

Every timed response and final state is checked by the unchanged driver.
Raw histograms, numeric process samples, projection/observer/WATCH/access
post-checks and all paired ratios are retained. Throughput, CPU per operation,
batch P99, RSS and PSS remain distinct metrics. There is no automated
performance acceptance. Three blocks/min1000 are reporting conditions, not
confidence bounds. Later working-set, wide-value, resident-memory and durable
panels remain declared but unexecuted in this job.

## Publish and preserve both workflow copies

Root alone publishes and executes this kit. Install runtime files under
tools/research/pr158_current_zero_native_ci_r2 on the research branch
research/pr158-current-zero-native-ci-r2. The workflow must exist in BOTH places:

1. .github/workflows/pr158-current-zero-native-ci-r2.yml
2. tools/research/pr158_current_zero_native_ci_r2/pr158-current-zero-native-ci-r2.yml

The second copy is one of the fourteen pinned inputs. The packet includes
identical local copies at its root and under workflow-install/.github/workflows;
publication-files.json supplies both exact destinations. Omitting the helper
copy previously caused a pre-compilation R1 publication failure and must not
be repeated.

Ubuntu24.04, Rust1.100.0, a90-minute job timeout and70-minute internal deadline
remain unchanged. The candidate checkout uses depth2, providing its exact
common parent. Always-upload retains native-results on failure. The inherited
supervisor never signals a reaped leader's old group number; uncertain cleanup
stops hashing/archiving of still-live evidence. No unknown process kill, lock
bypass, additional permission step, or product execution occurs in source
preparation.

The frozen R1 source, original actual ZIP, independent review and R2 product
source packet remain separate and unchanged. Actual R2 correctness and
performance outcomes are still pending.
