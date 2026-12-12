# F: Failover terminal ownership — correctness candidate, resource HOLD

Base: `a0979111a021489014550549fb1177ed83d55637`. A requested this scope in
PR #158 comment [7641224009](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7641224009).
Source preparation only: no product build or test execution accompanies this
checkpoint. The four changed Rust files were formatted with rustfmt 1.11.0
(stable Rust 1.100.1); planned actual compilation remains Rust 1.100.0. A owns
final service integration; this branch does not merge the PR.

Payload-order repair base: public `23d02a2d9a5b23e3b597b70618a2d3e6b20db421`,
which has the same tree as the retained native checkpoint
`fc76706c718f865c0524bbc09472d2cb366cfb3b`. This repair is source-only: no build,
exact execution, native witness or GNU probe was run.

## Interfaces and preserved behavior

`Failover::request_stop(&self)` permanently closes attempt admission, cancels
background progress and unparks owned threads. `Failover::join(&self) -> io::Result<()>`
requests stop and actually joins every registered generation, including retired
attempts and TLS destructors. Concurrent joins wait for the same completed result;
the worker ThreadId remains available while another caller owns its handle, so a
self-join fails instead of waiting on itself. Cleanup recovers poisoned cold
guards without clearing their poison. A failed worker does not skip later joins.
Each original worker slot retains its panic payload until every native join has
completed. The owner then publishes the sticky result, releases its joining gate
and notifies other callers before dropping payloads without a working lock.
Payload Drop may reenter the same terminal owner. A concurrent sticky-error return
proves native joins, not completion of arbitrary payload destructor resources.

The existing active mutex linearizes command publication/spawn/handle retention
with terminal closure. The cold worker lock is taken after active during spawn;
terminal wake releases active first, and all actual joins release the worker
lock first. The outer owner must stop/drain producers and hold no activity,
control, active, history, apply or storage guard during these calls. An attempt
already waiting for such a guard needs that owner to release it; this leaf does
not invent an interrupt for storage or move joins into a command/reactor turn.

Terminal stop is not a synthetic ABORT: it does not overwrite WAITING/SWITCHING,
roll back a replica role or rewrite resume metadata. Both existing polling loops
also observe permanent closure. An error already returned before stop therefore
retains the original SWITCHING-error cleanup; a terminal stop cannot hide that
rollback by replacing its phase with CANCELLED. Existing shutdown's ordinary ABORT,
FAILOVER parsing/validation, timeout/force behavior, generation checks, cursor
capture before active, configure/disconnect sequence and normal resume/error
cleanup remain. Begin-switch adds a closed check under active so a captured old
decision cannot enter SWITCHING after permanent stop. Normal ABORT can still
admit a replacement before the old worker/TLS exits; serializing attempts behind
one long-lived worker would change that behavior and is not used here.

Worker ownership storage is allocated only on the first attempt. Stop/join of an
unused Failover does not initialize it. The ordinary command hot path has no new
check; only FAILOVER admission/transition and terminal operations use the new
gate. No throughput, latency or allocation improvement is claimed.

## Explicit unresolved resource boundary

Completed handles are retained until terminal join. Repeated attempts can grow
this private collection without a live-time bound, so this is **resource HOLD**,
not a final adoptable bounded lifecycle implementation. `is_finished` is not
used as an exit witness. There is no chained join, waiting reaper thread, forced
old-generation serialization, native unsafe code or second platform witness.
A's shared native-exit helper/API remains the dependency for later safe normal-
time reclamation. Explicit outer-owner join is the completion guarantee; Drop
requests cancellation and does not claim to join itself or another worker.

## New narrow controls, not yet executed

All names have prefix `replication::failover::lifecycle_tests::`:

- `waiting_attempt_stop_joins_bound_source_with_external_runtime_retained`
- `retired_attempt_tls_does_not_serialize_replacement_but_terminal_joins_both`
- `rejected_spawn_rolls_back_publication_and_later_attempt_can_be_joined`
- `self_join_is_rejected_while_external_join_owns_the_handle`
- `poison_and_worker_panic_do_not_skip_retired_or_current_actual_joins`
- `panic_payload_drops_after_all_native_joins_and_reenters_terminal_join`
- `terminal_stop_fences_handoff_after_history_capture_without_changing_role`
- `stopping_switching_attempt_preserves_published_replica_target`

The first, retired-generation, spawn-rejection and poison controls execute the
real bind closure with a Memory EngineSource. A controlled TLS destructor holds
the actual source/runtime, signals entry, and waits until explicitly released;
the tests then require standard joins, source Drop, every TLS completion and no
safety-deadline expiry. Weak is used only to establish the bound ownership graph,
not as an exit test. Spawn rejection is an injected OS-spawn boundary error.
The SWITCHING role control uses actual native Memory role publication and
`begin_switch` with a test-only no-op receiver launch; it is not a new network,
PSYNC, durability or Native reopen proof. The earlier four lock/protocol tests
are unchanged. Their existing evidence is inherited, not rerun here.

The added eighth control places a real panic attempt before a later real attempt
held in TLS. It observes the second handle being taken after the first native
join, before releasing that TLS gate. Payload Drop must then observe completed
TLS and reenter the same Failover join with its sticky error. Failure cleanup
opens every controlled gate before joining. Signal safety deadlines are not a
deadline for native join or reentrant deadlock: run exact controls under A's
external process hard deadline.

Still required: independent source review, actual compilation/exact tests,
normal-time bounded reclamation, and A's combined successful/failed shutdown,
public serve exit and first Native reopen acceptance. Existing F promotion,
feature matrices, backlog and Weak decisions remain separate and unchanged.
