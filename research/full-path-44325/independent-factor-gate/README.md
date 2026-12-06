# #124 independent source-factor and reduced-candidate verification

Exact baseline: `44325f294f171bded4c1c1d11e3caa9b88b9e24f`.
Original integrated PR: `42d57e20efe0822de9a19dfd1e2a6d2c7ef44ea4`.
The final comparison is the same PR with only `fn counter` reverted to the
baseline implementation. Counter boundary tests are retained. Nothing in
this study changes WAL encoding, when success is acknowledged, expiry cleanup,
or the compatibility contract.

## Source-factor decision

- Retain the private Postcard bulk decoder. With a warm, hash-checked legacy
  WAL, 4,096 × 16 KiB opened in 0.404× baseline time in Write and 0.486×
  in Sync; all six pairs in each mode favored the isolated decoder. The
  corresponding 512 KiB ratios were 0.372× and 0.441× (six of six each).
  64 B reopen was near parity. Every reopened value was byte-verified, and the
  process-kill/reopen controls did not change the WAL bytes.
- Retain explicit `ByteStore::shrink_to_fit()`, not on any default hot path.
  On the same executable, after decreasing from 1,048,576 entries to 1,024,
  the median PSS went from 150,400 KiB to 82,564 KiB when explicitly trimmed.
  Hold stayed at 150,400 KiB. Applying trim took a median 18.32 ms; subsequent
  refill took 243.0 ms versus 205.4 ms with hold. All surviving, absent and
  refilled values were verified. This is for sustained contraction, not rapid
  churn; PSS is allocator/environment dependent.
- Do not retain the counter-only optimization in this PR. In six fixed-work
  TCP hot-INCR blocks it took 1.028× elapsed time, 1.002× server CPU, and 1.269×
  P99.9 versus the two main controls. P99.9 improved in two of six. The same
  baseline binary also varied (0.318–1.489× on that quantile), so this does
  not establish a causal latency regression, but it does not justify shipping
  the hot-path change. Earlier direct-handler results remain in the archive.

## Method

Same source path and locked Rust 1.100.0 for main-A, decoder-only,
counter-only, original integrated and main-B; the two fresh builds of main
were byte-identical. Per block, candidate duration/CPU/tail ratios use the
geometric mean of the two main observations. A/A is main-B / main-A. Lower
values are favorable. Order is rotated and reversed on alternate blocks.
The shrink test uses a single binary with an explicit hold/trim choice.
Process affinity does not guarantee physical host exclusivity.

The first run contains 144 reopen, 90 ordinary TCP, 60 Sync and 12 shrink
process records. The wire panel uses the shipped server and the archived
checked driver (16 connections, 131,072 verified responses per process).
For Sync, four writers each wait for 256 individual acknowledgments, then
the server is killed and every final value is checked on reopen. Sync
latencies are descriptive P99 from 1,024 observations/process; no P99.9
conclusion or device-power-loss claim. Operating-system input and output
timing are included where measured. The open-loop companion measures from
intended arrival, and keeps client pre-send timing separate.

To rebuild from a disposable checkout with both exact revisions fetched,
copy this directory outside the checkout and run its `build-factors.sh`
with that output directory as the argument. Extract `hot_common.rs` and
`hot_cpu.rs` from the original `tcp-evidence.tar.gz` under
`tcp-evidence/drivers/`, and compile `rustc +1.100.0 --edition=2024 -O hot_cpu.rs -o hot`.
Run `python3 factor.py recovery wire sync` there. For shrink, compile
`shrink-factor.rs` as a temporary workspace example on the original PR,
copy the executable as `shrink-factor`, and run `python3 shrink.py`.
For the reduced candidate, build the final production tree and copy its
server as `selected/recovery-trim`. Use the same `hot`, `main-a`, and `main-b`
with `selected/factor.py`. The `mixed` executable is the C++ driver in
`../mixed-large-interference`, built with `g++ -O2 -pthread -std=c++17`.
Run `selected/gate-mixed.py` for the mixed profile.

## Exact reduced production candidate

- For 16 KiB values, Write/Sync reopen medians were 0.457× and 0.476×
  baseline. Each was faster in five of six pairs; the adverse pairs
  (1.573× and 1.745×) remain in the receipts.
- GET, SETEX and INCR fixed-work elapsed medians were 0.944×, 1.014×
  and 0.970×. Small Sync (64 B) and 16 KiB Sync elapsed medians were
  0.937× and 0.974×, with P99 of 0.875× and 0.970× in this fixed-work
  diagnostic. These are single-host observations.
- Closed-loop INCR P99.9 was 1.402× even with the original counter
  implementation restored; the identical-main A/A median was 2.337×.
  Closed-loop SETEX P99.9 was 1.118×. Do not drop these adverse tails.
- At 40k scheduled small GETs/s with 50 large cycles/s, the planned-arrival
  P99.9 median was 0.997×, but the paired range was 0.437–3.989×, and
  the same-binary paired range was 0.092–11.396×. Send-to-reply alone
  was 1.983× (only one better pair of six); that result is not erased
  by the scheduled median. At zero large cycles/s, P99.9 was 0.891×
  with a wide range. This local runner does not certify either the
  absence or the cause of a tail regression.

All 36 selected recovery and 36 selected Sync process records checked
reopened state. The selected fixed-work wire panel checked 7,077,888
responses. The open-loop panel checked 3,600,000 small replies and 2,250
successful 512 KiB SET NX / GET / DEL cycles. Run `python3 verify.py` from
this directory for receipt cardinality, and `python3 summarize.py` here and
inside `selected/` for the paired numbers.

**Gate:** keep this narrower production diff for review, not a blanket
performance or ready-to-merge claim. The hosted template is for an
isolated evidence branch only; it does not add a workflow to the production
PR. Recheck the exact pinned tree with A/A controls on both hosted jobs.
