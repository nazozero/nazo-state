# D: reactor-owned pending Lua completions

Status on 2026-12-11: independent source candidate and common public oracle
prepared; no product compilation, execution or performance measurement.

Base: `1267f6822fb2c9bfd1eaec2fa6718b7966be413a`.
Branch: `research/pr158-session-d-completion-count-20261211`.

The separate AtomicBool presence candidate remains unchanged and unexecuted.
This alternative does not add shared state to the original completion queue.

## Why the reactor already knows whether completion work can exist

Each reactor privately creates its own Arc<Completions>. Production hands
that Arc only to the successful Executor::dispatch path for a connection
removed from that reactor's peer table. The worker writes exactly one
Finished for each successfully executed task, including ordinary connection
termination and returned errors. Failed dispatch already returns ownership
without manufacturing a Finished; the inherited eager fixes preserve that
contract.

A local usize therefore counts successful dispatches minus returned Finished
items. Zero proves that there is no task or completion owned by this reactor's
queue, so it can skip the old take(). A positive value retains the original
queue and Mutex behavior. This is a count, not a boolean: multiple different
connections can be dispatched before the next completion drain.

Only three production edits are made in reactor.rs:

1. Initialize the local count to zero beside the unchanged eager queue.
2. Skip take when zero; otherwise take the same Vec. Decrement as the first
   statement for every Finished, before any result check or continue.
3. Increment only in the successful-dispatch branch.

The queue, worker, sender, wake, admission and their creation times remain
unchanged. There is no new producer-side store, shared atomics, allocation,
unsafe operation or alternative persistent execution path.

## Normal ownership sequences and boundaries

| Sequence | Accounting and resource ownership |
|---|---|
| Worker finishes before dispatch returns | The reactor is still in the same synchronous call stack; its increment necessarily precedes its next take. |
| Several successful dispatches before a drain | Each increments the count; each returned item independently decrements it. |
| Successful send, completion not yet ready | Count remains positive and the original empty Mutex check remains in use. |
| Finished returns false or an error | Count decrements before the existing branch frees the slot and drops the owned connection/Permit. |
| Poller re-registration fails | Count already decremented; the original slot/free/error behavior is unchanged. |
| Dispatch is rejected | No count increment; the existing dispatch code returns the socket/Permit and claim. |
| Normal connection close and later slot reuse | The transferred slot stays absent from free until its existing completion path returns it; a later successful dispatch increments independently. |
| Coalesced or old wake notification | A notification does not change the count. The original queue is still checked whenever a transferred connection exists. |
| Early reactor return or shutdown | The scalar is discarded without owning or releasing resources. Existing Task/Finished/Arc ownership performs exactly the original cleanup. |

The count cannot overflow in the current ownership model: every pending task
owns a distinct, allocated peer slot. Underflow would mean a producer inserted
a completion without this reactor's successful dispatch, which the unchanged
production code has no path to do. The source proof fixes these facts to this
base; adding another producer or moving dispatch to a different owner would
require revisiting the accounting.

## Common public oracle, not yet executed

The two new test functions use only existing public commands and embedded
APIs and can be added identically to parent and candidate:

- TCP: RESP2/3 and Memory/Write/Sync; ordinary GET/SET/PING before the first
  Lua task; four overlapping connections with EVAL/EVALSHA/FCALL and ordered
  ordinary replies; shared two-INCR script results; normal QUIT and fresh
  connections; acknowledged Write/Sync state and function-library reopen.
- Embedded control: the same three stores and protocols, ordinary replies,
  EVAL/FCALL state and acknowledged Write/Sync reopen.

These are normal requests. There are no failure-injection hooks, races forced
inside production, attack requests or external services. After clients finish
QUIT, the new module sends public SHUTDOWN NOW, requires an empty EOF and
checks that the child exits with code zero within five seconds. Both the
initial server and each reopened server take that path. The shared fixture's
existing kill fallback has a live child only if a test exits before this
normal shutdown completes. Reopen is therefore checked after actual orderly
shutdown; it does not claim abrupt process-loss or physical power-loss
durability.

Overlapping connections do not by themselves prove that runtime pending or
batch size exceeded one. The unchanged owner contract and exact source delta
are the accounting proof; an actual hidden count is not inferred from client
traffic.

When A applies the change to its optional-Lua combination, the local count
must have the same Lua cfg as the already gated completion queue. The dedicated
Lua-only TCP module and the new Lua-only embedded test can receive precise
gates; no ordinary mixed test module needs to be disabled.

## Costs and evidence limits

The source adds one local usize, one zero check per reactor turn, one increment
per accepted dispatch and one decrement per returned completion. A usize is
eight bytes on the studied 64-bit targets, but optimized register allocation
and spill layout determine actual stack cost. No fixed eight-byte stack
increase is claimed without inspecting the compiled artifact.

The no-pending path no longer calls the queue Mutex. The pending path still
does; long-running scripts may therefore pay a branch with the same empty
Mutex probes as before. Existing queue/worker initialization and retained
heap footprint remain. Neither this argument nor smaller shared state proves
end-to-end benefit: full-feature TCP and embedded ordinary/Lua controls,
high completion rates, CPU, P99 and memory still need the same frozen direct
comparison and unfavorable-result retention.

`tools/redis_compat/prove_completion_count.py` verifies the exact three reactor
edits and byte equality of ten runtime/dependency inputs to the eager base.
Its report explicitly distinguishes source facts from unobserved runtime
values. It does not compile or execute the product.
