# Session A: exact-source observed-owner correctness gate

Prepared source only. No Rust compilation, runtime test, service, performance run,
CI dispatch, remote push or PR comment was performed while preparing this gate.
A runtime pass exists only when every required named test actually executes and
the corresponding run artifact reports `runtime_passed: true`.

## Sources and scope

The current unexecuted migration follows published integrated commit
`5e8c32034265a12b35a156f99495fdf901088594` (tree
`b8075183b5b20546d1d93374c7363a1d9ecf60c0`). This base includes the inherited
embedded and TCP EXEC fixture expectation correction for builds without Lua.
The prior local base `aef2a1be5c0e713ed968490e8b16a11aa5553659` has the same tree;
this migration directly uses the actual published base. The earlier 1428 pair
(`ac83ee813be27a504b14febb6f0641b73a212aae` /
`14439c3fda3230d33dd63c56799bce15da7dd8ed`) and the earlier migration identities
remain preserved as provenance, without performance acceptance. Previous CI
observations do not establish a runtime pass for this new pair. The common-test parent
must directly follow the frozen base, and the candidate must directly follow
that common parent. The root-published `frozen-pair.json` records the actual
remote base/parent/candidate commit IDs AND independently verified tree IDs.
Local commit IDs are provenance, never an assumption that the remote can fetch
them. Original assertion hashes are embedded in this gate; it does not fetch the
old local oracle commits.

The original lifecycle oracle and diagnostics-family assertions come from
`fb8046c03bbccb39534c0b599b6ba636a10496c2`. Run `48812144945` compiled zero
tests in all six jobs because the shared unit-returning `encode` helper omitted
one semicolon after a bool-valued match (`E0308`). Both new arms add that same
semicolon, changing no assertion. The gate removes only that exact helper
correction before checking the entire original file's frozen hash; it records
the actual corrected file identity separately. The six failures and original
artifact identities remain in `prior-run-48812144945.json`.
The accompanying ordinary Engine run `48812144855` also reported formatting
differences in the added backend-error fixture and test-module order. Both arms
apply exactly those formatting edits, keeping all assertion expressions and
runtime declarations unchanged.
The production candidate is migrated from
`de48a75a5ae1ec53a6de3733eb6cce68838071e2`. Its actual direct-entry adapter differs
between arms; the assertions, gate script and roster do not.

One separate test supplements the original assertions with a controlled
`Engine::get` backend `io::Error`. It checks both RESP versions and ordinary versus
caller-owned entry. The original error, untouched output prefix, live caller
Probe, restoration of the previous owner, and (when enabled) restoration of the
local replication effect scope are observed. This is distinct from a RESP
`-ERR` reply and from the existing callback-unwind test. No disk error is induced.
The source ordering audit and existing effect-scope tests remain necessary; this
single interface test does not claim to instrument every internal Drop event.

## Matrix and actual execution

The independent research-branch workflow runs each parent/candidate arm in isolated jobs for:

| Configuration | Service feature selection | Required named tests per arm |
| --- | --- | ---: |
| full | the checked-in nine-capability default | 16 |
| no-lua | all eight non-Lua capabilities, no defaults | 16 |
| minimal | no default service capability | 12 |

Each arm runs the same three original owner tests, the one backend-error test,
MONITOR identity/location, EXEC connection controls, the existing native patch
and persistence fixture, three diagnostics-family tests and two client-tracking
publication/reopen fixtures. Full/no-Lua also run the four existing replication
scope success/error/unwind tests. The minimal graph explicitly records those
four as absent by capability, and still requires all four generic owner tests.

Cargo builds only the service lib and the two named integration targets. The gate
captures the complete Cargo JSON artifact metadata and the actual first-party
rustc commands. Exact core/server feature closure is derived from both committed
manifests; every selected executable must report that same service feature set.
No-Lua/minimal reject actual compiled Lua dependencies. Exact test binaries,
rosters, stdout, stderr, exit codes, source identities and checksums are retained.
A `--list` check is followed by `--exact` execution. Zero matched tests, ignored
tests, missing required names, an unexpected graph or any failure stop that job;
no fallback or retry substitutes for the original observation.

## Profiles and resource boundary

The initial frozen-file template selects Cargo's ordinary **test** profile. It is named as
such and is not release validation. A frozen `release` profile uses the
checked-in `debug=1, lto="thin", codegen-units=1` without overrides, and verifies
actual first-party compiler flags and ThinLTO for the test executable. Neither
path uses `SERVICE_CGU`, `--config`, or the older service CGU128 correctness mode.
Inherited Rust flags and Cargo profile overrides are cleared and recorded.

`--execute` is accepted only on the isolated GitHub runner. Local invocations may
prepare plans and run the synthetic Python controls. Each job has its own source
checkout, target directory, deadline and original logs. Only changes to `frozen-pair.json` on `research/pr158-a-observed-owner-*` branches
trigger the push gate; manual dispatch is also available. A placeholder file is
explicitly `not-frozen`, so all test jobs skip and no test pass is claimed. The
workflow has no pull-request trigger, contents-read permission, and no stored
Git credentials.
This first paired correctness closure uses the ordinary test profile only; a
second release matrix is not scheduled. No product performance or benefit is
asserted by this gate.

After root reviews and publishes the exact pair, verify the complete trees, fill
`frozen-pair.json` with the published IDs and common profile, set `status` to
`ready`, and update the source manifest for that separate infrastructure commit.
Pushing the frozen file on the dedicated research branch schedules the isolated
jobs; it does not require a workflow-dispatch API. The measured source checkouts
remain the two frozen pair commits, whose assertion and gate bytes must match.
Until execution, every result is `prepared-not-executed` / `runtime_passed: false`.
