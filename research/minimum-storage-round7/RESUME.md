# Recovery — round 7 R1 source freeze

Restored Q6 R3 `dcd79a70eea2dbd3939fddb242e87d7d79342efc` from #34 and
verified the local clone against the remote branch. Prior C1/C2 evidence is
complete and is not being replayed. F's latest inherited source is
`564a15be867ba8c7c8d2f621bf1d637641317dce`.

Current work isolates hash recomputation, full-hash filtering, record size,
occupancy and lazy capacity changes. Root production files are unchanged.
The commit containing this R1 file freezes all source, plans, dependencies and
actual native-target binaries recorded in measurement/BUILD.json. No timing
conclusion has yet been reached in this new round.

Completed gates: four controls tests / 140,000 differential operations,
17 baseline-filter tests (14 inherited exact semantics + 3 predicate/borrowed
identity checks), model unit test, allocator/hash-wrapper census unit test,
strict all-target Clippy/fmt, 32 full-state harness smoke processes and seven
aligned census correctness smokes. Smoke durations are not accepted timings.

Next declared execution: measurement/plan.json (29 jobs / 403 serial balanced
processes), then census/PLAN.json (31 processes / 311 count rows). Preserve
partial failures and never overwrite a campaign name. Independently audit all
checksums, summaries, integer latency histograms and source/ELF identities.

Read README.md and review/PRIOR_AND_COST_AUDIT.md. All tests, timings and
unresolved boundaries will be fixed before final handoff to F.
