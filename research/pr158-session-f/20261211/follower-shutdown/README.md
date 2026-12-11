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

The negative observation requires the original receiver view to remain active,
the same upstream to remain configured, and the source to remain alive after the
shutdown callback has exited. It captures counts and the event sequence before
cleanup. A future implementation that has already revoked the upstream is allowed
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
