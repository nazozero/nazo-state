# F Cluster terminal lifecycle — correctness baseline, resource HOLD

- Base: `a0979111a021489014550549fb1177ed83d55637` (#158 head including
  TimeSeries routing-fence fix). No prior capability/election result is rerun.
- Branch: `research/pr158-session-f-cluster-lifecycle-20261212`.
- Decision: **HOLD / NOT ADOPTED**. All successful bus thread handles are owned
  and terminally joined, but completed handle metadata accumulates with starts
  until terminal cleanup. This is not bounded reclamation or a performance win.

## Thin API and A integration contract

`Cluster::request_stop(&self)` permanently closes private bus spawn admission,
wakes the listener and parked workers, and requests network cancellation.
`Cluster::join(&self) -> io::Result<()>` additionally requests stop, then truly
joins both managers and every registered incoming/outgoing worker without
cluster state, registry/spawn, history, control, apply, or storage work locks.

A owns the irreversible service admission fence and drain. That fence must
return before these terminal calls; failed `SHUTDOWN SAVE` recovery must not
call them. Follow the service producer dependency order: Failover must finish
its real join before Follower receives permanent `request_stop`. Call join
from an external service owner, not from a bus worker or its TLS destructor.
Startup failure uses a separate rollback: activation channels close and all
created threads really join. Only clean rollback, under the same registry
gate and with no permanent stop recorded, resets startup/transport state for
retry. The permanent bit is never cleared; panic/poison remain fail-closed.

The private bus flag does not replace A's shared admission fence. Existing local
route changes and promotion still use the shared background transition; command
replies retain their existing already-exclusive path. No terminal gate is held
around network I/O or ordinary routing/commands.

## Ownership and cost boundaries

- Accept uses existing `native_io::Poller` plus `admission::wake_pair`, with
  poller creation on its worker and destruction before registered sources. A
  startup channel reports setup errors before manager activation. Accepted
  sockets explicitly restore blocking mode. No external self-connect is used.
- The original connect/read/write timeouts remain: outgoing 500 ms / 2 s,
  incoming 3 s, synchronous publish/broadcast/manual RPC 100–300 ms. `Wire`
  checks stop at each underlying read/write, connect boundary, target boundary,
  and before frame application. Buffered or continuously progressing legal
  frames cannot keep `read_exact`/`write_all` retrying past the stop predicate.
  Stop uses `ConnectionAborted`; real I/O results retain their byte progress.
- This is cooperative cancellation, not instantaneous interruption of the
  current blocking syscall. In-flight work and durable config publication can
  complete. Filesystem I/O and arbitrary TLS destructors have no new deadline.
  There is no per-connection cloned FD or transport-cancellation registry.
- A private publication mutex covers reserve/spawn/handle publication. Stop
  cannot miss a successful spawn; self-join checks synchronize with publication
  before acquiring the terminal-only gate. IDs remain through all native joins.
- Poison is recovered only for terminal ownership cleanup, never cleared for
  normal work. Panics do not skip later joins; repeated joins retain failure.
  Panic payload destructors run after native joins and after releasing locks.
  A concurrent sticky-error return does **not** prove arbitrary payload-held
  resources are released. Payload destructor panic may propagate after joins.
- Late TLS caller identity may be unavailable: the unwind-build guard rejects
  that call before locks. No panic-abort recovery or new cross-OS exit witness
  is claimed. No successor chain, reaper, or new unsafe code is introduced.
- Cluster owns its config lock and primary/follower Arcs until its last strong
  Arc drops. Workers can exit with an external Arc retained; config-lock release
  is a separate event. Native data reopen still requires A's full owner cleanup.
- Owner allocation exists only inside an enabled Cluster object. Disabled
  Cluster introduces no ordinary single-node path or per-command check. Bus
  I/O gains stop checks; fixed manager poll/wake ownership has explicit cost.

## Evidence and remaining work

Candidate-only tests are in `cluster/bus/lifecycle_tests.rs` (5) and
`cluster/bus/lifecycle_bus_tests.rs` (6): controlled real TLS exit; two
terminal callers; body/TLS self-join rejection; poison and panic payload reentry;
spawn rejection and permanent late-launch rejection; idle listener wake with
external Arc; config-lock ownership; real incoming and outgoing traffic;
second-manager rollback; and cancellation within a buffered next frame after a
complete positive frame. Cleanup releases every fixture gate and performs real
joins before assertions. No Weak-count or sleep-based completion oracle is used.

Pre-run controls after unexecuted `0022ceddd2c3d99741adaf6dd841ed28bc6b226c`: failed-start
listener rebinding is recorded before supplemental cleanup; the panic worker
precedes a gated TLS worker, and payload Drop is checked before gate release.
The two-caller test does not prove the second caller reached terminal-gate
contention before the first completed. Final native joins have no internal
test deadline; root must enforce its external 90 s per-exact / 600 s group
process limits. These limits are not production lifecycle deadlines.

Retained counterexample: root executed public `b4e779a4f0fdb5a4788778093f10d19e49deca68`
(tree `d352a65966a03bd908deee63845d9d8d5c5cc409`): the nine exact controls passed,
but the Cluster group was **83 passed / 1 failed**. The original same-fixture
`demotion_tests::manager_start_failure_releases_listener_before_return` found
that permanent shutdown on the first launch failure prevented retry. Raw
evidence remains at `/workspace/scratch/9769885248d9/f-cluster-lifecycle-results/cluster-debug/`
(`source.json`, `cluster-regression/{result.json,stdout.log,stderr.log}`);
nothing is copied or recalculated here. The original assertion is unchanged.

This follow-up adds a same-Cluster failed-start → successful real TCP retry
and a real TLS-gated rollback race where permanent stop must prevent reopen.
These two controls and the revised product have **not** been executed here.

This follow-up executed only static formatting: rustfmt 1.11.0-stable
`(20ddd01716 2026-11-25)`, absolute binary under
`/workspace/scratch/f24e11454917/toolchain/rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin/rustfmt`,
exit 0. This is not pinned-toolchain compilation or test evidence.

Next: root runs isolated targeted compilation/oracles and checks A outer-owner
composition. A's shared bounded native-exit/reclamation work remains unresolved;
this Vec baseline cannot be integrated as the adopted production solution.
