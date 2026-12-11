# Session E: complete reduced service validation

Product baseline: `02aa9828e274bd9276964c7a92989f77fd08aaff`.
This follow-up changes test configuration, one diagnostic expectation, and one
test fixture's byte ownership type only.
It does not change product code, the inherited correctness oracles, or the
ongoing parent/candidate handoff study.

The previous `capability_` filter did not run the complete service suite. Three
CI invocations now select only `nazo-state-server`, remove target/name filters,
and keep unrelated Sentinel, Vector, TimeSeries, and Probabilistic capabilities
enabled. The configurations are:

| Service features | Core Search | Purpose |
| --- | --- | --- |
| sentinel, vector, timeseries, probabilistic | off | JSON and Search absent |
| json, sentinel, vector, timeseries, probabilistic | off | JSON without Search |
| sentinel, vector, timeseries, probabilistic | on via `nazo-state/search` | Dependency feature unification |

The union invocation retains `pipefail` and the original Cargo artifact/feature
receipt, which must prove that the core has Search while the service has neither
Search nor JSON. Workspace/all-features selection is deliberately absent from
these three invocations because it would change the closure under examination.

`diagnostics_families.rs` now checks the Search index error counter when Search
exists and its absence when Search is unregistered. All generic diagnostic
assertions remain active. Searches of other service tests found no additional
certain unguarded Search command expectation; that static review does not stand
in for running these expanded suites.

Local checks: focused rustfmt, whitespace validation, and the frozen source
manifest. Runtime acceptance is pending the published CI run. Existing filtered
all-capabilities-off and individual capability gates are retained; no platform,
optimized-build, throughput, tail-latency, CPU, or memory result is claimed here.

## Retained compilation counterexample

The exact `02aa9828` correctness job `149913245234` in run `48764681823`
failed during all-features Clippy compilation with E0277 at
`src/native/search/order/tests.rs:51`: its new pair-transaction fixture returned
`Change<&[u8]>`, but that private transaction API requires `OwnedBytes`.
No functional suite in that job ran. The raw log is retained by session E, and
the excerpt and byte hash accompany this follow-up.

The fixture now returns a fixed ten-byte array. Arrays implement `OwnedBytes`
with `OWNS_BUFFER = false`, so it still exercises the intended equal-length
in-place copy path. Replacing the fixture with a `Vec` would compile but skip
the branch the test is meant to validate; that substitute was not used.
