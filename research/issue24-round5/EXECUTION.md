# R1 source freeze and finite execution contract

This is new source after recovery checkpoint R0, not an execution receipt.
The actual R1 commit is published in Issue #24 before running this contract.
No historical candidate tests or measurement matrix will be replayed.

## Correctness and compiler gates

Run once on the published source:

```sh
python3 research/issue24-round5/scripts/run_checks.py
```

The dependency-free crates use exact Rust 1.100.0 / Edition 2024. The driver
records source and binary SHA-256, current commit, full commands and output.
It runs format checks, the six new action tests, four new native/chart tests,
strict Clippy and release builds. Each command has a 90-second finite limit.
The final certificate enumerates every linear action, raw read set, actual
overwrite set and one canonical basis for every control/summary subspace in
dimensions one and two over GF(2): 6,432 configurations. For every one it
independently enumerates observation fibers and possible assignment/control
outputs. Its oracle does not use the row/column-space criterion. This finite
certificate supplements the written proofs; it does not prove them.

The TTL witness has generic keys and non-Clone native payloads. It verifies
an exact-expiry boundary, stable boxed payload identity, destruction,
new-incarnation reinsertion, refusal to renew expired records, and 4,096
mixed steps against explicit deadlines. Common cohort offsets may only
decrease and time may only increase. Expiration enumeration/reclamation is
an explicitly charged scan. This does not support arbitrary cohort deadline
extension, concurrent transactions, or durability.

The rank-two chart witness validates same-span basis changes, raw queries
and arbitrary point assignments across all six invertible binary 2-by-2
charts. It changes only the current chart and two control values; it does not
materialize an n-row basis. Its 4,608 mixed steps are a bounded test of that
small codec, not a measurement of full grid feedback during arbitrary
high-dimensional basis changes.

Failures and corrections receive distinct receipts/source freezes. The
driver refuses to overwrite completed evidence. No passing test is counted
as a new performance result.

## Intended targeted hardware screen after these gates

The screen will compare semantically matched direct, ordinary eager lazy-tag,
scanning and factored representations on the new dense feedback interface.
It will include arbitrary absolute point writes, nonzero and zero feedback
controls, simultaneous two-action batches, pure point workloads, and a
full-coimage family whose best simple global-lazy method is the witness
itself. The latter is not presented as an invented faster competitor.

Freeze the exact matrix runner before timing. Use verified logical affinity,
five deterministic randomized-order repetitions and independent latency
passes. Bind the actual binary to its source, retain every aggregate row,
and inspect actual timed code rather than a detached wrapper. End-to-end
trace digests and all final raw values are checked outside timing.

No comparison with #32's absolute times is valid: the operation interface is
different. Clock sampling overhead, setup, full input/trace retention,
construction/destruction, allocator census, and any absent PMU resources
must be named explicitly. This environment does not expose physical CPU
topology or physical exclusivity; timings cannot be called formal hardware
admission. The real PMU result must be recorded, not inferred from this
source review. All general engine, concurrency and durability claims remain
outside this screen.
