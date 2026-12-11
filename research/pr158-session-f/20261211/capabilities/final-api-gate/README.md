# Completed strict API gate continuation

The two-cell continuation on `101e99c5d4f9e0f5ebc99b81ce5915ac17d54dd5`
completed successfully in [run 48786788278](https://github.com/nazozero/nazo-state/actions/runs/48786788278).
The exact source/tree stayed clean before and after execution. The original
full matrix `48775007041` remains a failed run; its completed results are
inherited without being relabelled or repeated.

The real independent fixture enabled native Replication while keeping the
server's feature array empty. Both exact positive controls ran and passed,
including native policy and Write/Sync/local-publication behavior. Cargo's
actual artifacts record core Replication present and service features absent.

With fixture defaults disabled, the original unchanged strict oracle accepted
exactly the fixture's `E0599` at `store.native_set_replica_mode(true)` (line 6),
exit 101, the expected package, and a failed build-finished record. Actual core
and server artifacts both omit Replication. The 33 compiler warnings are
retained: this is not a reduced-feature Clippy `-D warnings` result.

`verify.py` performs 98 offline checks against the complete original 196,844B
ZIP, raw Cargo messages, actual feature arrays, exact test listing/results,
Git source identities and the unchanged strict predicate. It launches no
compiler, server or benchmark. SHA-256 of the archive is
`0c3649c3c964730c6a8ee03af0dc513e2cd10d7d9a3930b50e6b4f301abd4e4e`.

The original matrix's 191 exact executions and 1,277 protocol observations,
and this necessary two-test positive rerun, are recorded separately. The
two tests are not new semantic coverage. The completed scope is all fourteen
currently applicable F matrix cells across the preserved original and this
continuation. The two Search/JSON-dependent cells remain inapplicable to this
F-only feature graph, and the A/D/E combined graph still needs its own actual
feature and nonzero-test checks.

The ZIP retains executable hash receipts rather than the executable bytes.
The exact `101e99c5` ordinary [CI 48786788235](https://github.com/nazozero/nazo-state/actions/runs/48786788235)
also completed its correctness and default ThinLTO release-correctness jobs;
the optimized-correctness and native-service jobs were skipped. The retained
job/step response records those statuses separately from this two-cell gate.
The two-cell builds are O0 correctness builds; no runtime performance conclusion
is inferred. Run `python3 -B verify.py --repo /path/to/repo --output /tmp/review.json`
from any directory to recompute the retained result.
