# F: real receiver shutdown ownership oracle

Registration: 2026-12-11 17:03 UTC (2026-12-12 01:03 Asia/Shanghai).

Base: `7b434a55b2d6718453ed5857234efed7c9eda8cb`. Branch:
`research/pr158-session-f-follower-shutdown-20261211`.
This checkpoint contains two common tests and a `cfg(test)` module declaration.
It changes no production behavior and proposes no shared Shutdown or runtime fix.
At this registration the source has been formatted and checked for whitespace;
it has **not** been compiled or executed locally. Expected outcomes below are
predictions to be checked in the independent CI run, not recorded observations.

## Exact tests and predicted parent result

| Exact libtest name | Prediction on the frozen parent |
| --- | --- |
| `replication::follower::shutdown_tests::shutdown_now_revokes_receiver_source` | Fails only after total cleanup, with `F_SHUTDOWN_RECEIVER_SOURCE_RETAINED` |
| `replication::follower::shutdown_tests::explicit_stop_after_shutdown_releases_receiver_source` | Passes, including actual source Drop and non-upgradable Weak after total cleanup |

Run each name in a separate process with `--exact --nocapture --test-threads=1`.
Keep the server's **complete default feature set** enabled. These are research
oracles; the intentionally failing test is not an integration-ready product change.
CI must preserve the original stdout, stderr, exit code, exact source/tree/profile,
actual compiler invocation and test executable identity. Do not convert an unrelated
fixture or cleanup error into the designated expected counterexample.

## Real chain and causal ordering

Both tests create the native `Memory` store, call the real `runtime::bind`, and
enter the real single-listener `reactor::run`. A real TCP client successfully
executes `SET` and `GET`, then `REPLICAOF` to an owned loopback TCP upstream.
That upstream reads the actual RESP `PING` and holds its socket without replying.
The client issues exactly `SHUTDOWN NOW` and observes connection closure.

The test joins the reactor thread, and waits for the shutdown callback thread's
actual exit. A test-only `EngineSource` wrapper records view entry/exit by thread
name. A thread-local Drop witness, owning only the trace, separately records
actual worker thread exit after the worker closure has released its source Arc.
There are no sleeps, no manufactured STOPPED state, no transport override and no
additional strong source owner retained by the test. Deadlines are failure guards;
socket events, condition variables, joins and thread-exit witnesses order success.

The unretracted-parent observation requires the original receiver view to remain active,
the same upstream to remain configured, and the source to remain alive after the
shutdown callback has exited. It captures counts and the event sequence before
cleanup. The epoch is captured after PING and before SHUTDOWN. An implementation
that has already revoked this epoch is allowed
to complete the worker asynchronously: the oracle waits for the revoked worker's
actual exit instead of racing its scheduler.

The positive control calls the existing `follower.configure(None)` after the same
real shutdown chain, then waits for actual receiver exit. Both paths perform the
same final cleanup before their result assertion: configure None, wait for receiver
exit, finish/join the reactor and shutdown callback, release/join the controlled
upstream, drop the shared test handle, and require source Drop plus Weak failure.
`F_SHUTDOWN_CLEANUP` contains the final event trace; `F_SHUTDOWN_OBSERVATION` retains
the earlier observation. The negative assertion is evaluated only after successful
total cleanup. Setup or cleanup failures have different markers and are invalid
counterexample evidence.

## Full-build owner control and scope

Full-feature `script::work::install` eagerly starts a `nazo-lua` worker that also
holds the source while waiting on its task channel. Keeping `Waiters` for cleanup
keeps that channel open. Therefore source Weak survival alone does **not** identify
the receiver. The oracle reports receiver, Lua, reactor and shutdown views
separately. It drops the final shared handle only after the receiver is stopped,
then verifies Lua thread exit and source destruction. It does not disable Lua to
hide that other owner, or claim that follower cancellation fixes every owner.

The boundary is the Memory-backed, real `runtime::bind` plus single-listener
`reactor::run` lifecycle. It is not an executed Sync durability test, a proof about
every public CLI/admission branch, a throughput result, or an assertion of a
production-wide leak. Process exit can mask an in-process receiver still running.
Shared lifecycle integration belongs to session A, coordinated with D.

Relevant frozen source: [receiver initialization and loop](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/replication/follower.rs#L384),
[shutdown finish and callback](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/shutdown.rs#L166),
[reactor entry and return](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/reactor.rs#L19),
[Lua source owner](https://github.com/nazozero/nazo-state/blob/7b434a55b2d6718453ed5857234efed7c9eda8cb/crates/nazo-state-server/src/script/work.rs#L101).

Next: independent exact parent execution; preserve both outcomes before proposing
any production change. No existing replication performance cells are rerun or
combined with this oracle.

## Candidate cold leaf, separately registered after the original common tests

`pub(crate) fn Follower::revoke_receiver(&self)` acquires existing locks in
`apply -> state` order, advances the existing epoch, sets `connected = false`, and
takes the old client/socket. After both locks are released it marks the old client
closed, wakes it, and shuts down the old socket in both directions. It does not
join a thread, call into storage, change active replica role, or erase the upstream,
replication ID, offset, selected database or failover metadata. Socket shutdown is
best effort as in existing configure; epoch revocation remains authoritative.

The caller must first fence service termination against all role/background
transitions. The leaf is not a permanent ban on future configure calls and is not
called by production Shutdown in this candidate. In particular it must not be
invoked while holding Shutdown's active lock or a shared owner lock that can block
an incoming commit. Session A owns that fence, ordering and eventual integration.

The fence is a substantive precondition, not an inference from client shutdown.
On frozen 7b, FULLRESYNC first acquires primary history and follower apply, then
installs the RDB; only later does it create/register the formal replication client.
`shutdown_quiesce` waiting for registry activities therefore does not, by itself,
prove that a bootstrap snapshot cannot commit across the final persistence flush.
A must establish the ordering of an already-running full-sync commit, final flush,
terminal fence and receiver revocation. This leaf supplies no new per-frame gate
and does not claim to solve that shared lifecycle boundary.

The failed-close path must remain recoverable. Revoking a receiver before a SAVE
that later fails would discard its running generation while preserving the same
configured upstream; a repeated configure to that same target can return early.
Do not assume that clearing native replica mode or calling configure(None) under
Shutdown's active lock is a valid rollback. The forthcoming real SAVE-I/O-failure
common control will require the existing receiver to continue applying bytes and
the service to remain readable. A owns the correct success/failure ordering.

Candidate-only exact positive control:
`replication::follower::receiver_revoke_tests::revoke_receiver_preserves_role_while_releasing_worker`.
It runs the same real silent-PING shutdown chain, calls the leaf, waits for the
receiver's actual exit, checks preserved role/resume metadata and the advanced
epoch, and verifies the leaf did not reenter the engine/role callback. It then
performs the same total cleanup. A silent PING peer is a connecting peer, never
reported as successfully connected. This added control is also unexecuted at
registration.

## Pre-execution common-oracle scope correction

The earlier unexecuted `f095f626` common oracle tied receiver release to
`active = false` and `upstream = None`, matching its configure(None) positive
control. That is too narrow for A's explicitly requested role-preserving teardown
contract. Its source remains in Git; no execution result existed or was discarded.

The revised common oracle captures the receiver epoch after real PING and before
the shutdown request. Success requires that generation to be revoked and the real
receiver's one view and thread to have exited. It does not require promoting the
replica or deleting its upstream. If the generation remains unchanged, the parent
observation still requires the original receiver view to remain active with the
same upstream and a live source, and still fails the designated assertion only
after complete cleanup. Revoked workers are awaited by their exit event, with a
failure deadline but no sleep or timing-based ordering. The original two exact
test names, wire chains, cleanup obligations and parent predictions are retained.

## Terminal cancellation after an earlier panic

The cold leaf recovers poisoned apply/state guards only to advance epoch and
remove/close the old transport. It does not clear either poison bit; normal
business locks retain their existing behavior. This avoids a second panic when
an owner uses the cancellation leaf on an unwind/error exit, without claiming
that partially updated replication state is safe to resume.

Candidate-only control
`replication::follower::receiver_revoke_tests::revoke_receiver_cancels_poisoned_locks_without_unpoisoning`
deliberately poisons both locks on an isolated thread, then verifies cancellation,
unchanged role/resume metadata, both poison bits still set, the old client marked
closed and actual TCP peer EOF. This is a synthetic poisoned-lock control with
real owned sockets, separate from the real-runtime common counterexample. It is
registered but has not been executed locally.

## Real refused-connect common case

`replication::follower::shutdown_tests::shutdown_after_real_connection_refusal_revokes_receiver`
uses the same real service and a test-owned listener that has been closed. Before
issuing SHUTDOWN it requires the actual receiver's `receive` call to return OS
`ConnectionRefused` with a raw OS error. A `cfg(test)` observation point immediately
after the unmodified real receive call records only result kind/raw OS error into
the source's thread-local trace. It does not replace the result, synthesize an
error, override transport, or change retry logic. The original production loop is
otherwise untouched. The expected unchanged-parent marker is
`F_SHUTDOWN_REFUSED_RECEIVER_RETAINED`, evaluated after total cleanup.

The common helper now counts thread starts and exits separately, so a failed
shutdown followed by a later successful shutdown can be observed without treating
the earlier callback's exit as the later callback's completion. The existing
single-worker receiver checks still require exactly one receiver view and exit.
This remains pre-execution registration; no result is claimed.

## Completed FULLRESYNC common case

`replication::follower::shutdown_tests::connected::shutdown_after_fullresync_revokes_receiver`
serves an actual RDB snapshot produced from a separate native Memory store, with
replication ID `1111111111111111111111111111111111111111` and starting offset 37.
It completes PING/REPLCONF/PSYNC, waits for the replica's exact offset-37 ACK,
checks its registered client and connected metadata, and reads the installed
snapshot value through the real service before issuing SHUTDOWN NOW. Thus this
case covers a completed full synchronization rather than the earlier silent-PING
connecting phase. The unchanged exit chain is predicted to fail with
`F_SHUTDOWN_CONNECTED_RECEIVER_RETAINED` only after receiver/source/peer cleanup.

The controlled peer can send a later SET plus GETACK and require the exact full
owned-stream ACK offset; this provides the subsequent failed-SAVE recovery gate.
It does not run an independent database implementation or synthesize storage
application. This source has not been executed locally.

## Real failed-SAVE recovery common control

`replication::follower::shutdown_tests::connected::failed_shutdown_save_keeps_connected_receiver_applying`
starts from the acknowledged FULLRESYNC connection. Through actual CONFIG commands
it selects an owned temporary directory and a `dbfilename` that is already a
directory, then sends `SHUTDOWN SAVE NOW`. The real snapshot write/rename must
return the service's shutdown error; no error is injected. The test waits for that
shutdown callback to exit, requires the service not to be stopped and the original
receiver epoch/connection to remain active, then sends new SET and GETACK bytes
from the same upstream. It requires their exact applied ACK offset, reads the new
value over the original service connection, and receives PONG. The unchanged
parent and the unintegrated cold-leaf candidate are both predicted to pass.

After successful recovery, the test performs a separate successful shutdown as
part of cleanup. It counts both shutdown callback threads independently. External
upstream cleanup is now included inside the common cleanup boundary, before the
`total_cleanup_complete` event and before any test result assertion.

`F_SHUTDOWN_SAVE_FAILURE_RECOVERED` emits schema
`pr158-f-shutdown-save-recovery-v1` with equal `epoch_before`/`epoch_after`,
`offset_before = 37`, larger exact `offset_after`, `connected_after = true`,
`follower_active_after = true`, `shutdown_stopped = false`,
`read_after = "after-failure"`, the actual expected wire-error text and
`same_receiver_thread = true`. It is emitted only after all runtime/peer cleanup
has succeeded. This checks Memory snapshot SAVE failure and continued replication;
it does not claim native Sync durability coverage. It is still unexecuted locally.

The final planned matrix is five common exact cases (three unchanged-exit-chain
counterexamples and two positive controls), plus two candidate-only cold-leaf
controls. The leaf is not wired into default Shutdown, so both arms must still
exhibit all three old shutdown retention counterexamples. A's eventual owner
integration is separate work and must rerun the same common lifecycle gates.
