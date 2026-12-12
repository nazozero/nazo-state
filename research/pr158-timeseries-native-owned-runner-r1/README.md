# Exact-source R3 update

R2 helper `62b346857b0eb1c124ca1dfb6cf6ddb99c232600` actually ran in Actions 48909720826. Full candidate normal probes passed 102/102 and full targeted Rust tests passed 18/18. The TimeSeries-only candidate failed compilation because `Args::skip` was available only to Search+Cluster, and the normal jobs reported formatter differences. Those observations remain failures for that exact R2 source.

This R3 pair changes the observed formatting on both common test files and the candidate transaction module, then extends the existing `Args::skip` cfg to TimeSeries. Original probes, targeted selectors, helper process ownership, expected parent failures and feature contracts are unchanged. Updated source identities are in `plan.json` and `native-source-pins.json`. New source gates must run; R2 success does not certify R3. The following author material describes the original R2 preparation.

# Current native TimeSeries owned-node gate, R1

This package is source-only. It has not been parsed by Python, formatted,
compiled, linked, or executed by its author. Root owns actual execution and
publication. There are no product changes in this helper package.

## Fixed source arms

- Parent/common: c4130c70efda4d751c1dad8ea3e1204bb8a19c33,
  tree 4ad4e3956c0572e6a8abf4dad2da5c09a506406c.
- Native candidate: 2192b62bd7cf2ba795e3b1d1dec24e520eb2b64e,
  tree 14cdfd497c510f9dcc43833d593fe71983d63727.
- Both are the separately frozen direct-e08 protocol pair. They do not include
  the separately validated Cluster/TimeSeries fence change. Integration needs
  its own source identity and gates.
- This package refuses descendants, dirty sources, edited source pins, or
  runtime formatting. If rustfmt changes either product tree, freeze a new
  pair/pins explicitly before associating actual results with it.

## Minimal executable gate

Materialize the eight executable/configuration files in this directory using
the immutable blobs in source-receipt.json. Keep the selected product arm in
its own clean checkout, outside new evidence and target directories.

Run one arm:

    python3 -B run.py --arm parent --repo /absolute/common-checkout \
      --output /absolute/new-parent-evidence --target /absolute/new-parent-target --execute

Use --arm candidate and its matching checkout for the other arm.

The original probe.py, wire.py, owned.py and fixed Cargo verbose-output parser
are byte-identical to the actually executed R2 diagnostic at
a22953e735b788a522636535973ab6ade12b0777. The normal environment, normal-closure
validator and original classifier function bodies are also byte-identical.
Only the fixed source-arm binding and an additional exact 102-check/category
and known-parent-failure validation are added.

Each arm builds normal library and binary artifacts first in separate,
initially empty full and timeseries-only targets, then executes the same
original 102 observations on two real loopback nodes per configuration.
Across both source arms this is 408 original observations, not a rerun result
and not a new count of accepted tests. These fresh normal O0/debug0/CGU256,
LTO-off artifacts are for correctness only. Full service has the original ten
feature markers; timeseries-only has only the service timeseries marker and
core fixed-clock/key-watch/persistence/timeseries. Actual Cargo artifacts,
normal paths, profile fields and fresh status are checked before any dev/test
build. Lua-target absence is proved only by this actual normal closure, never
by the later test graph.

The parent keeps exit code 1 and product_contract_passed=false when it
reproduces the exact counterexample. A runner-level
expected_negative_observed=true does not make that product arm pass:
full must fail only the two DB7 checks; reduced must fail the original
fourteen remote queries, one caller-ACL check, and two DB7 checks.
The remote failures must remain two unknown EVAL_RO errors and twelve
"command not supported in MULTI" errors. Candidate success requires the
unchanged probe's finite product contract to pass; all failures remain raw.

The original probe writes RESP integer text and bulk hex. Some original
request records also contain Python arbitrary-size JSON integers. Never
parse and reserialize these actual files through JavaScript Number; hash and
retain their original bytes, or analyze with an integer-preserving parser.

## Existing Rust contracts, without another protocol implementation

targeted_gates.py runs only already frozen common/private tests. It adds no
test or product API. It uses the unchanged owned-group supervisor, invokes
Cargo in the inherited group, saves actual return codes/stdout/stderr, and
requires the exact libtest names, statuses and counts. A compiler error with
Cargo exit 101 cannot masquerade as an expected-red test: actual FAILED test
lines and the one matching libtest summary are mandatory.

For each source arm, use new, separate test target/output paths:

    python3 -B targeted_gates.py --arm parent --kind full \
      --repo /absolute/common-checkout --target /absolute/new-test-target \
      --output /absolute/new-gate-evidence --execute

The supported kinds are full, timeseries, and minimal. The first two select
exactly the same service feature arguments as the normal builds. Minimal
uses --no-default-features only and exercises the one disabled-capability
marker test; it is a targeted test configuration, not another normal-closure
absence claim.

- Full: three common tests in both arms. Candidate additionally requires
  twelve native/transport tests, two query/accounting tests, one queued
  deadline/key-plan test: 18 total.
- Timeseries-only: same three common tests; candidate requires eleven
  native/transport tests, two query/accounting tests, one queue test: 17 total.
  The one active-Lua private test is explicitly absent.
- Minimal/no-TimeSeries: one shared disabled-marker test in both arms.
- Parent common tests are required to fail as libtest assertions. Candidate
  tests are required to pass. Parent gate wrapper exit zero means only that
  the expected negative was actually observed, with product_pass=false.
- The tests retain their own thread, real TCP, Memory/Write/Sync reopen,
  expiry, ACL, large-timestamp/open-context and transaction contracts.
  The top-level libtest scheduler is serial; internal concurrency is intact.

For every gate or probe, upload only its sibling "-public" directory.
Raw files are copied there only after the owned group is actually quiescent.
An unproven group produces only the top-level execution receipt. There is
no nested setsid in the gate's Cargo subprocess. Unexpected return, cleanup
escalation, missing tests or a partial roster is not accepted.

## Scope and remaining work

The Rust tests already exercise native binary timestamp/float fidelity;
read-only/recursive and active-Lua rejection; destination-only grants,
revocation at EXEC, DB selection and staged reads; typed unsupported/disabled
errors; fresh-connection fallback and original absolute deadline; malformed
frames; and large LATEST state not reconstructible from ordinary DUMPs.
Normal 204 probes establish the real full/no-Lua owned-node path, unchanged
AUTH/named-ACL behavior, DB7 propagation, read-only source DUMPs and live TTL.

Scripted Rust peers establish protocol boundary behavior. They are not
evidence that a particular external Redis/old Nazo executable interoperates.
The old legacy query.lua stays byte-exact; its known large-timestamp/open
LATEST precision deficit is still unresolved. This gate does not introduce
the old six-case rejection to hide that deficit.

The extra Python scripted-peer/normal-native supplement was deliberately
removed from this first executable package, because it duplicated existing
Rust coverage and delayed actual validation. Its unattached draft blobs are
listed separately as not runnable/accepted. One draft incorrectly expected
four physical retained rows from the public TS.RANGE response; the source
uses a logical retention cutoff and returns only its last visible sample.
That draft never ran, is not a product defect, and is not part of any gate.

A native peer scan may now run on a reactor where old EVAL_RO dispatch used
the Lua worker. This is an unresolved scheduling/cost-transfer risk, not an
observed regression. PEER_TAIL_DESIGN.md specifies a separate normal-O3
counterexample. Passing this correctness package does not establish unused
resource savings, throughput, CPU, P99, RSS, or global PR acceptance.
