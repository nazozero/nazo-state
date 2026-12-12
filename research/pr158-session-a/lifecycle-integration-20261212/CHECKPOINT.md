# Lifecycle composition preparation

Session A; 2026-12-12 08:35 +08:00. Prepared only: no build, test,
performance run, publication or acceptance claim for this combination.

- Base: `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`.
- Terminal gate and its tests: exact `7ca56332734a864b648462f77dba90fd9238c1a1`.
- Receiver cancellation: private leaves `927b04fbd64cb323a06c69271c90ed8ee40077c5`
  and `29e24e4c3947891dbaf5dbf73e648aed1f409675`, with the live-Session test
  correction and both shared shutdown oracle files from
  `e26a002ed7924a652546b7f32c619375ade291e0`.
- FULLRESYNC: exact common oracle files/declaration from
  `aca6bdb53ac2167894e7fb37ccae42582c77e28b`; exact cold-gate hunk from
  `87d8f43210c72ba2df48f388221360455f16ebe1`.
- New connection: after successful persistence returns, outside Shutdown.active,
  kill Lua -> terminal admission -> revoke receiver -> existing finish/close.
  The failed-result path and shutdown_resume remain byte-for-byte unchanged.

## Overlap decisions and evidence

- Kept e08's `recover_test_role_unwind`; existing cluster tests still use this
  helper. Its deletion in F's broader tree is outside these selected leaves.
- Kept A's `cfg(any(cluster, replication))` on background_transition and io;
  it supplies F's replication-only requirement (`cluster = ["replication"]`).
- No shared oracle assertions were adapted. Both shutdown files are exact e26
  bytes, both FULLRESYNC files are exact aca6 bytes, and the terminal files are
  exact 7ca bytes. Nine source-composition checks and `git diff --check` passed.
- Source manifest updates only these source files and this checkpoint. No
  unrelated HLL, prior F tree, old artifacts or negative-control reruns imported.
- This is a sparse checkout. Git tree validation finds all 2,710 manifest paths
  in the candidate's 2,711-file tree; all nine changed entries match their files,
  and every unrelated entry remains identical to e08. No missing-tree defect.

## Remaining work

- Wait for F's final cfg gate and D/F's cold stop/join APIs. Current revoke
  cancels; it does not establish that all receiver/source owners have joined.
- Wire service teardown after single-reactor run, before multi-reactor joins,
  and on partial bind/startup failure. A scope-local stop guard must run before
  thread::scope's automatic joins; no worker registry is introduced here.
- Keep terminal/revoke outside active/control/history/apply/storage guards;
  keep final joins on the service owner, avoiding shutdown-worker self-join.
- Validate this exact composition with the inherited common oracles, including
  failed SAVE continued apply, permanent close and real worker/source release.
  Independent leaf passes do not establish combined correctness or performance.

## Bounded background queue preparation

A now owns the original TS/Search four-worker, 64-slot queues through one lazy
`worker_queue::Queue`. The worker bodies and task error/completion code remain
unchanged. A single-worker/single-slot instantiation is available for BGSAVE.
Stop serializes with initialization/send; actual joins occur outside the queue
mutex. Worker identity remains available while another caller owns the handles,
so self-join cannot turn into a concurrent-join deadlock. Partial initialization
and startup unwind retain all created handle responsibilities.

On 2026-12-12, the standalone helper was compiled with Rust 1.100.0, O0/debug0,
and run under the shared heavy lock (inode265119), CPU0: seven actual-thread
oracles passed, zero ignored, in 0.04 s (build+test 0.731 s). They cover retained
queue/source release, one-worker reuse, partial startup/retry, panic with all
joins, self-join during an external join, poison-preserving startup cleanup, and
unused/late activation. This is **not** a server build, full-feature gate, Native
reopen proof, or default-release performance acceptance.

The queue state adds cold ownership/Condvar metadata; active pools retain worker
IDs and handles, and the factory/dispatch representation changes. No claim of
zero layout/code-generation cost is made. Whole-service owner wiring and its
combined tests remain pending.
