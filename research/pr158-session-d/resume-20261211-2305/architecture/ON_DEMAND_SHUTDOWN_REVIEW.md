# D on-demand worker: terminal shutdown boundary

Status: independent source review only. No Rust build, product service, or test was run. Product inspected in `on-demand-native`, subsequently verified clean at `d8927a7cdf3252f80a3f1a18e5951857cab578f7`; this report does not modify product files.

## Concrete remaining window

The existing path does **not** exclude the first worker being created after terminal shutdown:

1. `Connection::step_with_session` reads `record.closed` at entry (`lib.rs:390`). The reactor checks `shutdown.stopped()` only at loop entry (`reactor.rs:83`).
2. The Lua interception (`lib.rs:580–611`) calls `Executor::claim`, sets `script_offload`, and breaks **before** `clients.admit_command`. It has not announced an admission Activity, set the Lua script phase, or acquired the admission control mutex.
3. The reactor proceeds from that returned connection to `Executor::dispatch` (`reactor.rs:271–300`). There is no intervening stopped/closed check. `sender_for` currently starts its first thread unconditionally once it finds a registered Starter (`script/work.rs:76–105`).
4. In between those two steps, a real shutdown can complete. Its busy check observes the Registry script phase, not the separate Executor busy claim. The claimed but not dispatched command therefore does not hold shutdown quiescence open.
5. `Shutdown::finish` holds `active`, writes the attempt STOPPED phase and `stopped = true`, then marks client records closed (`shutdown.rs:165–183`). The already claimed connection may then reach `sender_for` and create the formerly absent worker.
6. The newly created worker enters `step_with_session`, observes the closed record, and returns without executing Lua. Thus the demonstrated new delta is resource lifetime/startup after the terminal boundary. This review does not demonstrate a Lua data mutation or durability violation.

The same window can straddle two peers in one reactor running list or two owner threads. A single closed check at the start of `step_with_session` is insufficient because it precedes the actual handoff.

## Minimal meaningful private oracle

Use the existing resource-test helpers and real native lifecycle; no product hook is required for the stopped-before-dispatch interleaving:

- Register the CountedSource with the Lua executor and bind the same source using `shutdown::bind`.
- Register a real connection Record and acquire its actual Permit. Call the real `step_with_session` on buffered EVAL so it sets `script_offload` and obtains the actual claim. Assert sender remains absent and the Record is not executing.
- Execute SHUTDOWN NOW through a second real Connection (or the actual Shutdown command entry), then bounded-wait until stopped and the first Record is closed. The shutdown source callback must exit; account for that one CountedSource entry separately from Lua worker entries.
- Call the ordinary `dispatch` with the originally claimed connection, Permit, completion owner, and wake.
- On the present implementation this reaches the existing `before_spawn` seam and starts a worker after stopped. Its completion returns `Ok(false)` without creating a Lua Config. Do not treat this source prediction as an executed observation.
- After a fix, require dispatch rejection, zero Lua spawn attempts, absent sender, no completion, socket EOF, Permit returned, busy released, waiters awakened, and bounded source/Waiters release. Keep existing successful retry and hot dispatch tests unchanged.

For the stronger concurrent guarantee, add a narrowly scoped cfg(test) gate inside the cold-start critical section and prove the real shutdown terminal publication cannot overtake an admitted spawn. The simpler sequential oracle alone cannot prove absence of a later check/spawn TOCTOU.

## Correct boundary and minimal implementation shape

A cold atomic `stopped()` check alone reduces the window but does not close it: shutdown can publish between that load and Builder::spawn. Likewise `finishing()` takes and drops the mutex before returning, so a later spawn remains unordered.

A small Shutdown helper can hold its existing `active` mutex across a closure: reject only an already terminal `stopped()` state, otherwise perform the first spawn and sender publication while the guard lives. `finish` publishes STOPPED under that same mutex. This creates a linear order without a new field or any added hot-sender access. The executor can reach Shutdown by upgrading the Starter weak Waiters reference on its existing cold path.

Do not blanket-reject PREPARING, WAITING, or FINISHING. Persistence failure can clear the attempt and reopen admission; requests previously waiting through that failure must not be newly disconnected merely because first startup was lazy. The strict requirement that can be closed without changing that behavior is no **first spawn after STOPPED publication**. An earlier, admitted spawn may overlap a shutdown attempt; the existing command admission then protects execution.

The suggested lock order is factory -> shutdown.active, used only on cold startup. Inspected shutdown paths do not acquire the executor factory while holding active. The spawned worker must not need to acquire active before the spawn closure can return; the existing design does not send its first task until sender_for returns.

This adds a cold shared-lifecycle method in shutdown.rs, so A should receive the concrete leaf delta. It does not require changing EngineSource/View, Lua entry signatures, shutdown grace policy, persistence policy, or the initialized dispatch hot path.
