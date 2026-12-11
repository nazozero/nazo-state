# Session A: shared client clock candidate

Base production source: `3207c15d75d926846fde6d3e368d4de81a4dca3d`.
Common oracle commit: `abcc84cb935283e31796626a072a5e2323fe5621`.
Topic branch: `work/pr158-a-shared-clock-20261211`.

The single production hunk changes `client::Registry::tick`. It first loads
the published elapsed millisecond and calls the existing relaxed atomic
`fetch_max` only when the new sample is larger. It preserves the sampled
`Instant`, elapsed-millisecond calculation, returned local sample, clock
resolution, strict idle-timeout boundary, and embedded maintenance cadence.
There is no thread-local clock cache, deferred maintenance, allocator change,
or feature reduction.

The shared value only moves forward. If a load already observes a value at
least as large as this sample, skipping an equal or smaller atomic maximum
cannot decrease that value. Otherwise the existing atomic maximum resolves
concurrent writers; an ordinary store would not suffice. All accesses to this
clock are relaxed and the clock does not publish unrelated client state.
This reasoning is a concurrency argument, not a measured performance result.

The two common tests use the real private `Registry`, `Record`, `observe`,
and `idle_expired` implementation. They cover delayed and repeated clock
samples, the exact one-second expiry boundary, disabled and blocked-client
timeout controls, and four concurrent producers with different permutations
of the same 4,096 elapsed milliseconds and an old final sample. Each producer
also checks its own client's observation after each submitted sample. They use no
sleep, fixed barrier, model registry, or time-dependent expected outcome.
The tests are unchanged between parent and candidate.

The first test-only publication `9cdaeaf8` stopped in both source-identity CI
gates because its two changed manifest entries had not been updated. No
compilation or test ran in that workflow; the original failure is retained in
`first-source-gate-failure.json`. The common oracle above corrects the manifest
and includes the per-producer observation assertions.

At candidate source publication, only formatting and diff checks have run. Parent and
candidate correctness executions and complete-build measurements remain
pending. Do not infer CPU savings from the removed write opportunity: the
newer-sample path adds a load and branch, cache-line sharing remains, and
compiler lowering and whole-program layout require actual examination.

Performance acceptance must compare the same full service feature closure,
Rust version and profile, source path, driver, workload, and CPU placement on
one runner. Same-binary A/A precedes balanced A/B and B/A pairs. TCP and
EmbeddedCommands both exercise this clock; Native is a control and has no
new production path. Keep Memory and persistent Write/Sync, short-value GET
and mixed read/write, single- and multi-client controls. Retain raw timing,
histograms, CPU/memory samples, correctness and reopen results, and negative
or inconclusive outcomes. This candidate is independent of the owned/view
Engine architecture series, Lua lifecycle, tracking, and replication gates.
