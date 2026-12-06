# Independent reproducibility and guard evidence for #124

Production trees tested: main `44325f294f171bded4c1c1d11e3caa9b88b9e24f`, reduced PR `eb23981611aaca9ab85b9b755c6668052ade2013`. No trace instruments, workload policy, or benchmark workflow enter production. The no-regression gate is not satisfied by a CI pass alone.

## Hosted artifacts

[Run 47592441210](https://github.com/nazozero/nazo-state/actions/runs/47592441210) and [run 47592411646](https://github.com/nazozero/nazo-state/actions/runs/47592411646) used exact pinned source and byte-identical A/A rebuilds in each job. All four downloaded archives matched the SHA-256 digests reported by GitHub. Copied receipts include source-binary digests and environment. Three jobs report Xeon 6975P-C/AWS, one Xeon 8573C/Azure; physical host exclusivity is not established. Run `python3 analyze.py` in `hosted/`.

Without large requests, the candidate had the worst scheduled GET P99.9 in 13/24 rotated blocks; at 50 large cycles/s it had the worst in 6/24. A/A ranges are too wide for causal attribution. Keep the no-bulk negative and the 64 B Sync adverse observations; do not combine or average these distinct charges into a single pass. Each Sync child verified 1,024 ACKs and four final recovered keys. Its P99 is descriptive; process kill is not power loss.

## Shrink lifecycle

One pinned executable, six fresh process pairs per growth size for timing, and three independent pairs with large-allocation counting enabled. All survivors, new values and absent values were checked. Allocation sums are requested bytes across calls, not peak resident memory. On this host, shrinking saved about 66 MiB PSS. A rebound to 65,536 kept that saving and took 12.6 to 8.7 ms in the refill phase, but adding shrink still cost roughly 17 ms. Rebound to 1,048,576 undid most of the resident-memory saving and added about 57 ms to shrink plus refill. In that refill, allocation calls with a requested size of at least 4 KiB increased from 0 to the observed 576 (median), totalling about 132 MiB in requests including intermediate tables. This does not justify moving reclamation into DEL/TTL or adding a guessed shrink policy.

## Direct handler isolation

Using the real RESP parser, Memory engine and reply encoding, a diagnostic example performed 2,000,000 exact checked 64-byte GETs per process, 36 processes. Both baseline copies were rebuilt from the same path and were byte-identical. Whole-block thread CPU, divided by verified operations, excludes socket I/O and time not scheduled. Candidate CPU ratio was 0.995 with paired range 0.906–1.103; A/A median 0.997 and range 0.670–1.259. It does not support an added CPU cost in the isolated parser/lookup/reply stage, nor qualify a TCP tail. The production Memory step and GET symbols in the release builds have equal instruction offsets, counts and mnemonics; relocations/operands are not byte-identical. This is a scoped binary comparison, not proof of whole-service equivalence.

To build the handler probe, copy `handler/probe.rs` to `crates/nazo-state-server/examples/pr124_handler_probe.rs` in a disposable checkout. Build `cargo +1.100.0 build --release --locked -p nazo-state-server --example pr124_handler_probe` at main, PR, then main again using the same path; save the three outputs as `main-a`, `candidate`, and `main-b` alongside its `run.py`. Use `handler/symbols.py MAIN_SERVER PR_SERVER` for the two production symbol excerpts.

## TCP stage tracing, local controlled probe

The experiment instruments the real Memory reactor in disposable copies of
the two exact source revisions. Both instrumented main builds are
byte-identical. Each one-core service served one open-loop client: 100,000
verified 64-byte hits at 40,000/s, no large objects, six complete orders per
candidate/baseline triplet, 1,800,000 responses. All timestamps are
monotonic. The server records the wall interval and thread CPU expenditure
of each `Connection::step`, only writing the trace after disconnect. For
the 100 slowest planned-to-reply samples per process, intersect the request
windows with real server-step intervals. A partial intersection charges the
entire step's CPU, making the resulting thread CPU share an upper bound.
See `step/trace-summary.jsonl` and `step/summary.txt`; raw binary traces
remain in the research workspace and their hashes are listed.

Across the 18 process summaries, the median of within-process worst-100
medians put 97.15% of elapsed time before the actual send and 2.25% or less
inside the server step's thread CPU by the stated bound. Those are separate
summaries, not additive partitions. Presend medians ranged from 0% to
99.44%; the largest step CPU upper-bound median was 17.58%. One run spent
substantial wall time in a server step with much less thread CPU. This
local instrumented profile demonstrates why these spikes cannot all be
modeled as added CPU instructions in the handler. It does not attribute
any hosted-run spike, exclude layout/OS effects, or pass the
unmodified end-to-end P99.9 gate.

In a disposable checkout, apply `step/inject.py` to each exact revision.
Save the three locked release TCP builds as `main-a`, `candidate` and
`main-b` in the same directory as the step driver; restore the reactor
after each build. Build `g++ -O2 -pthread -std=c++17 client.cc -o client`.
Run `python3 run.py` on Linux with CPUs 0–3 available, then
`python3 summarize.py`. The polling, durability and output production
paths are not modified in the PR.

## Hosted stage replication and the remaining acceptance boundary

The two [hosted stage jobs](https://github.com/nazozero/nazo-state/actions/runs/47593690227)
verified 1.8 million replies each, and the A/A instrumented binaries were
byte-identical within each job. The downloaded artifacts matched the published
SHA-256 digests. The AWS and Azure jobs did not reproduce the local machine's
dominant presend delay: for their worst-100 cohorts the cross-process presend
medians rounded to 0.00%. Server step thread CPU upper-bound fractions were
19.01% and 28.84%, respectively. Most elapsed time was after client send and
outside measured server-step CPU. This does not discriminate kernel delivery,
reactor wait, thread descheduling, client receipt, or time inside a server
step spent off-CPU.

Instrumented candidate scheduled P99.9 medians were 0.885× and 1.006× in
paired comparisons. A/A still ranged 0.147–2.138× and 0.357–4.229×; candidate
ranges also remain wide (0.224–4.176× and 0.192–3.342×). These probes neither
explain every uninstrumented outlier nor license removal of the endpoint gate.
The next decision-changing input is a Linux CPU environment where the
identical-binary control is repeatable, with both the no-large-object and
mixed scheduled loads. Repeating the same noisy hosts or lowering load would
not close the original gate.

## Checkpoint archive lock correctness

The evidence-only revision `9e7d54a` hit
[`checkpoint archive in use`](https://github.com/nazozero/nazo-state/actions/runs/47593646687)
in release CI. Archive locking code at that point matched main. Retaining a
duplicate file description deterministically reproduced the same rejection
after the original archive owner dropped. The minimal fix is the independent
checkpoint guard change from [#117, `62086c5`](https://github.com/nazozero/nazo-state/commit/62086c5d475a9378c476b932f24469b5a2a1051b),
without the unrelated generic replay decoder. The guard is constructed only
after successful acquisition and explicitly unlocks when the archive owner
exits, including on errors. Publication, lock sharing, filesystem ordering and
WAL encoding are unchanged.

The red regression fails with the same `WouldBlock` message; with the guard
it verifies exclusion while the first owner is live, acquisition while its
duplicate is still open, and that dropping the old duplicate cannot unlock a
different new owner. The release autonomy suite passed eight times
(18/18 each) locally. This is a deterministic reproducer for the ownership
mechanism, not tracing proof of which process held the descriptor in CI.
