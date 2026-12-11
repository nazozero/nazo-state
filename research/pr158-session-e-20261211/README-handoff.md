# Session E: real capability handoff correctness job

This job checks one immutable source commit across full and reduced builds,
using real JSON documents and Search metadata created by public commands.
It is a correctness experiment. Its O0 profile, command counts, execution
times and resource observations must not enter a performance report.

The product source is selected by a complete 40-character commit SHA. The
same script-owned detached worktree, at one fixed absolute path, supplies
every feature closure. The calling checkout is never reset, cleaned, switched
or compiled. The script leaves its own worktree, data and receipts in place.

## Files and execution boundary

- `capability_study.py` builds, freezes, links and supervises the experiment.
- `embedded_handoff_oracle.rs` is compiled from identical frozen bytes for
  the full and reduced programs.
- `README-handoff.md` describes the fixed experiment and artifact contract.
- Repeatable `--admission-oracle file.rs` supplies a common, self-contained
  public Rust test source for both reduced and union closures.
- Repeatable `--reduced-oracle file.rs` or `--union-oracle file.rs`
  limits a source to that single closure when needed.

The workflow should use an isolated Linux GNU runner, Python 3.11 or newer
and exactly Rust/Cargo 1.100.0. Set a 20-minute workflow job timeout and
upload the focused evidence paths listed below with an always-running artifact
step, including on failure or cancellation. Do not upload the target or frozen
dependency copies. The script has an 18-minute wall budget, leaving time for
workflow cleanup and artifact publication. No local build is required to
review or plan this job.

## Plan without executing

Set the source SHA to the exact reviewed capability commit, including any
required corrections. Do not pass a branch name, tag or abbreviated SHA.

```sh
python3 research/pr158-session-e-20261211/capability_study.py \
  --repo /runner/source \
  --ref 0123456789abcdef0123456789abcdef01234567 \
  --output /runner/artifacts/capability-plan \
  --cargo /runner/toolchain/bin/cargo \
  --rustc /runner/toolchain/bin/rustc \
  --plan-only
```

The SHA above is a placeholder. A plan validates argument syntax, executable
paths, the source checkout path and a new output path. It copies and hashes
the harness, declares profiles/features/order/budgets, and exits. It does not
spawn a subprocess: no Git fetch/worktree, toolchain version check, build,
link, native operation or embedded command is executed. Therefore a
`planned_only` receipt is neither source-resolution proof nor a passed
correctness result.

The output must not already exist and must be outside both the supplied
product checkout and the harness checkout. A failed run is never resumed
or overwritten; retain it and use a separately identified output for a
new explicitly authorized run.

## Execute on the independent runner

Use the same command with a new output directory and omit `--plan-only`.
Explicit `--cargo` and `--rustc` paths are required. A supplied rustup shim
is resolved to the real 1.100.0 binary; the script records the actual tool
hashes and `rustc -Vv`/`cargo -V` output.

If the exact commit object is missing, the script fetches that exact SHA
from the checkout's `origin` without updating a moving branch or
`FETCH_HEAD`. It requires a commit object and confirms the detached
worktree's HEAD equals the requested SHA. The resolved Git tree and SHA256
of every tracked regular file are recorded. Each build and final completion
must leave the source content identical and the worktree clean.

The build sequence is:

| Build | Cargo feature selection | Required actual core features | Required service state |
|---|---|---|---|
| full | service defaults | fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries, vector | Committed default closure, explicitly containing default/json/search |
| reduced | no defaults; sentinel, vector, timeseries, probabilistic | fixed-clock, key-watch, persistence, probabilistic, timeseries, vector | Exactly the four explicitly requested features, no JSON/Search |
| optional union | no defaults; nazo-state/search, sentinel, vector, timeseries, probabilistic | The same eight core features as full | Exactly the four reduced service features |

Full and reduced both build the `nazo-state-server` library. The executable
is the linked embedded/native oracle; this job does not start a TCP listener
or claim to test a server executable. Cargo uses `--locked` and an explicit
native Linux target triple obtained from the validated compiler.

Every flavor uses dev O0, debug info 0, LTO off, 128 codegen units, two
Cargo jobs and incremental compilation disabled. Debug assertions and
overflow checks are enabled. The standalone oracle receives the same code
generation settings. Environment overrides and removed conflicting variable
names are recorded; verbose Cargo stderr retains the expanded compiler
commands. Actual Cargo artifact profiles and feature sets are checked,
not inferred from directory names.

Verbose Cargo stdout can interleave JSON records with lines such as
`[crate 1.2.3] cargo:rustc-cfg=...`. The original stdout is retained in
full. The parser separately records only recognized crate/semver-prefixed
`cargo:` or `cargo::` directives, with their original line numbers.
Malformed JSON, unknown JSON record kinds and other text fail explicitly;
they are not silently discarded. Normalized JSON records and parser receipts
are additional artifacts, not replacements for the original stdout.

## Dependency and executable identity

Cargo JSON records distinguish the target `serde_json` from the build
script's host `serde_json` by the explicit target-triple output path.
Features alone cannot make that distinction: the reduced build can use
similar host and target feature sets.

Before another Cargo invocation, the script copies all reported rlib/rmeta
and proc-macro library artifacts into a content-addressed directory. Each
flavor's host and target dependency directories hard-link only to those
owned frozen copies. They never share an inode with the mutable Cargo
target. Explicit generated native link-search directories, if any, are
also copied; an unexpected external link-search directory is rejected.

The oracle links directly against the selected frozen `nazo_state`,
`nazo_state_server` and target `serde_json` libraries. It does not use
`build_drivers.py`, whose full-feature assumptions are unsuitable for
the reduced closure.

Every resulting ELF is hashed. Each handoff child is launched in its own
process group, and Linux `/proc/PID/exe` is hashed to compare the running
image with the frozen executable receipt. The oracle's embedded source
identity is also checked against the frozen common source bytes.
FNV identity is only an auxiliary receipt; SHA256 and complete values
remain the recorded provenance and state comparisons.

## Two normal process-handoff chains

The fixed order is:

1. Write: full `seed` → reduced `reduced` → full `verify`.
2. Sync: full `seed` → reduced `reduced` → full `verify`.

Each mode has its own empty store and evidence directories. Every phase
is a separate process; the next opener starts only after the preceding
process has closed the store and exited successfully.

The fixture contains two Hash documents, two JSON documents, two real
Search indexes and one ordinary string. Full public `FT.CREATE`,
`HSET` and `JSON.SET` produce the native documents and real FT/FD/FC
rows. The four documents share a deadline set with `PEXPIREAT` to the
seed process's real wall time plus 48 hours. The manifest stores that
single absolute UNIX millisecond value.

The reduced process first reads the complete native state before issuing
commands. It checks unavailable JSON/Search public entry points, protected
document writes, atomic rejection of a mixed multi-key write, conditional
no-ops, ordinary native/embedded writes and permitted metadata updates.
The predicted final state changes only the ordinary value and two
`no_evict` bits. Native document bytes and every real Search metadata row
must remain exact.

The restored full process again reads raw state before any query. It
verifies complete Search result order and JSON content, checks that the
queries did not repair the persisted bytes, and then really changes a
Hash and JSON title from alpha to gamma. Old matches must disappear and
new matches must appear. The remaining documents, ordinary key, metadata
and absolute deadlines are checked.

`PEXPIRETIME` is compared exactly, and native expirations are compared
as absolute UNIX nanoseconds using each process's normal clock mapping.
No injected frozen clock, remaining-TTL subtraction or rounding tolerance
stands in for a real reopen. An expiry drift is a preserved failure for
investigation; the harness never changes the expected value to make it pass.

This scope is clean-process checkpoint handoff. There is no SIGKILL,
torn-write, power-loss or crash-recovery guarantee from this experiment.

## Barrier and failure validation

For every phase the supervisor validates:

1. The child reports the expected phase, mode, PID, source identity and
   increasing event sequence.
2. Complete recorded response bytes equal the independent Rust fixture's
   complete expected response. Error records are retained.
3. Raw first-on-reopen snapshots and manifests match the independently
   predicted permitted transitions. The first snapshot precedes every
   command on that reopened store.
4. `phase_ack` reports a completed checkpoint and the exact expected
   manifest path and deadline. Only then does the supervisor send one
   newline.
5. `done` reports `store_closed: true`, the child exits 0, and the manifest
   remains unchanged after acknowledgement.

The supervisor drains ordinary oracle failures through their final
snapshot and exit, so an early failed check does not discard later
diagnostic output. Timeouts, malformed protocols and interrupts stop only
the process group created for that command. Remaining pipe bytes are
saved before closure. No global process-name matching or shared-port
cleanup is used.

A failed phase stops its dependent chain. The other fresh persistence
mode still runs when the fixed wall budget allows; this is an independent
case, not a retry. Any failure keeps the overall result nonzero. Build,
feature, source or toolchain failures stop execution rather than producing
a partially valid experiment.

## Shared admission and service/core feature-union tests

Append a separate `--admission-oracle /absolute/path/shared_oracle.rs`
for each common source, such as the raw catalog hint oracle and staged List
admission oracle. Each source is compiled and executed independently in
the reduced/core-off and reduced/core-on union closures. Single-closure
`--reduced-oracle` and `--union-oracle` are also repeatable. A source
selected through multiple options is copied once and runs once per requested
closure; sources are not combined into one libtest binary.

All shared tests run before the normal handoffs. Use the same study checkout
and exact same common source files for the parent and candidate SHA jobs.
Their SHA256 values are recorded and the copied files are never edited.
Parent assertion failures keep that job red; there is no expected-failure
switch to suppress them. These are correctness comparisons across independent
runners, with no machine-performance comparison.

The standalone test source must use public APIs and be self-contained.
It is linked with `rustc --test` to each requested frozen closure. Its cfg
contract is:

- `handoff_reduced` or `handoff_union` identifies the dependency closure.
- `feature = "name"` represents actual service features, which exclude
  json/search in both closures.
- `core_feature = "name"` represents actual core features. It includes
  json/search only in the union closure, and must not be confused with
  service admission.

The script first discovers tests using `--list --format terse`, rejects
zero or duplicate tests, then runs all tests with
`--nocapture --test-threads=1`. A passing summary must report exactly the
discovered number passed, with zero failed, ignored, measured or filtered tests.
Raw stdout/stderr are retained for each source and closure. `TMPDIR` is
an exclusively owned `output/owned-test-dirs/<oracle>/<flavor>` directory,
created before the test starts; `NAZO_CAPABILITY_OUTPUT` is also private
to that run. Failed tests' temporary persistent fixtures are retained for
artifact upload, while a successful test may clean up its own files.
The script itself never deletes test data or changes product time/deadlines.

A complete libtest FAILED summary, exit 101, an actual panic/failed
assertion record, and all discovered tests accounted for are required before
the result is labelled `counterexample_candidate`. Original panic text and
the common test source still require manual product/fixture attribution.
Build/link errors, timeouts, zero tests and incomplete/ignored/filtered
execution are recorded as invalid or incomplete evidence, never as product
counterexamples. One failing public assertion does not prevent the other
common sources/closures and normal handoff cases from executing if the
fixed budget remains. The final exit remains nonzero.

## Artifacts and acceptance

The output retains:

- `declaration.json` and the frozen common harness with SHA256 receipts;
- requested/resolved commit and tree, initial/per-build/final source
  manifests, actual toolchain and environment provenance;
- complete Cargo JSON and verbose stderr, actual expanded feature sets,
  target/host library selection, frozen dependencies and ELF receipts;
- one command directory per Git/toolchain/build/link/phase/test action,
  including argv, environment overrides, PID/PGID, timeout, raw stdout,
  raw stderr and result;
- Write/Sync native stores, phase JSONL, complete native snapshots and
  exact phase manifests, including all failures;
- per-source/per-closure shared test discovery, unfiltered output and private
  `owned-test-dirs` failure fixtures;
- `result.json` with every independent phase status and final acceptance.

Success means the six handoff phases passed, all immutable identities
remained consistent, and every requested shared oracle passed.
The workflow must check the process return code and retain artifacts even
when the result is incomplete. A plan, build success, checkpoint
acknowledgement alone or zero-test result is not correctness acceptance.

For the workflow artifact step, include root JSON receipts, `harness/**`,
`commands/**`, `builds/*/manifest.json`, `builds/*/cargo*`,
`builds/*/source-*.json`, `handoff/**`,
`shared-oracles/**` and `owned-test-dirs/**`. Exclude `private-target/**`,
`dependency-cas/**`, `builds/*/deps/**`, `builds/*/native-link/**` and
`worktrees/**`. Full dependencies stay on the runner for linking and audit;
their hashes remain in the uploaded build manifests. The declaration
repeats this upload policy in machine-readable form.

Current delivery status: source and static plan validation only. Actual
build and real-process evidence must come from the isolated CI run at
the final reviewed capability SHA.

## First workflow declaration

The first workflow compares parent `393594989443cff933cd15f32743ec270824f2c1`
and source checkpoint `02aa9828e274bd9276964c7a92989f77fd08aaff` in separate
correctness-only jobs (`fail-fast: false`). Both link identical raw-catalog and
List-admission public sources plus the explicit pending expired-catalog scope
consistency oracle. Each source runs in reduced and union closures, so there
are six shared runs before the six Write/Sync handoff phases. The expired FT
case remains a question to investigate and may keep either job red; results
are never masked. The latest local plan is only a no-subprocess declaration.

The workflow passes actual tool paths from `rustup which`. The resolver also
recognizes a hardlinked rustup shim by inode identity with its sibling named
`rustup`, not only by symlink resolution, before recording compiler hashes.


## First real build counterexample and shared prerequisite

Run `48765452712` at research `11d6568b` built and linked both full-feature
roles, then both reduced builds failed with the same three causes: trim's
unsized collect inference, the service's implicit getrandom std dependency,
and an incompletely gated replication DropIndex variant. No public oracle
or Write/Sync handoff phase ran. The raw parent/candidate ZIP hashes are
`e66db14c07221aa4deb0a26d9c90d5bd4a1485431191fe67908ed1be77552005` and
`7a721e54b4cec015a4bbdcd8fef498cbdf51cf6e790054d2b0ec423136aa223a`.

The next workflow identifies three exact product sources:

- `parent`, `40b63f412de611650317d11cb926f18494232383`: original393 plus the
  four-file common build prerequisite and source/evidence receipts.
- `raw_fix`, `a98c02bc17a13e91c0667c4d1d1b6aa564b7cc6a`: original02aa plus
  its test-only follow-up and the identical four-file common prerequisite.
- `scope_fix`, `5ca3ab2aed90459c488252306fc534bb2f900507`: direct child of
  raw_fix, adding the separately attributable retained-expiry/overlay fix.

The complete shared driver, original three public oracle files,
feature-closure contracts, failure classification, and handoff phases are
unchanged byte for byte from11d. All roles additionally run the exact same
10-test public `search_catalog_expiry.rs` from5ca. This source uses public
APIs already available at the parent and does not depend on a new private
fix helper. Each role thus runs 22 distinct public tests (7 raw + 2 List +
3 original expiry + 10 additional expiry) in each of the reduced and union
closures: 44 test executions, followed by six Write/Sync handoff phases.
The five new private transaction tests are covered by scope_fix's separate
product CI; they are not counted in this common standalone comparison.

The three roles remain on independent runners with fail-fast disabled.
Parent/raw_fix assertion counterexamples must remain visible; the workflow
does not turn an expected baseline failure into a successful job or skip
independent tests after it. The two pairwise causal questions are raw tracking
(parent to raw_fix) and physical-expiry ownership (raw_fix to scope_fix).
No result is inherited from compilation or predicted from the source.

Tree/ref identities are recorded in publications-v11 and publications-v12.
This prerequisite enables a real comparison and is not evidence that it has
already executed. The first run remains preserved as a build failure.


## Common oracle ownership correction after the second build attempt

Run48771201773 at research81ff compiled full/reduced product libraries and
the original three common oracle sources in all three roles, then failed
while linking the newly added expiry oracle. No shared runtime admission
or persistent handoff phase was reached. Product5ca's independent CI
identified E0277 in that new public fixture: `encode_string` returns Cow,
while the existing TransactionEdit conversion requires owned Vec bytes.

The next workflow uses the identical corrected public fixture in all roles:
SHA256 `da2c24d68650bbf5025c29e3276cd876aec8b93d00d9d760a1f23a6aafb1e5d0`. The only code correction is `.into_owned()` on
the replacement fixture; expected semantics and all assertions are unchanged.
Parent40b and raw_fix a98 remain fixed. scope_fix becomes `07a1ad5e3d4621da5670b8f2b277a92c38d5a213`,
a test-only child of5ca with identical production files. Its exact tree/ref
receipt is publications-v16. The original three oracle sources and complete
handoff driver remain byte-identical to11d. The first two build failures
remain preserved; they are not product runtime counterexamples.
