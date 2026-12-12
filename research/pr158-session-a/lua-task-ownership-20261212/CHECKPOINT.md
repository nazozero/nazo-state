# A: accepted Lua Task ownership

- Status: common controls only; **HOLD / uncompiled / unexecuted / unpublished**. No performance result.
- Product parent: `91f726d6cdacb2f4f89d44250d5e31c700a3e671`, tree `657359ee42a4f88aced51f655935b59cb4bd14f4`.
- Borrowed typed startup remains separately frozen at WIP `7895f6310ea8d7771b5f94e2d447cd102b1989d7`, tree `fd9059b57f60bcefc939b2dd4861832b7458cb78`. Its accepted-first-Task boundary is not validated by prior owner/startup controls. This prerequisite retains the eager parent and imports none of D's old completion-container changes.

## Common-control contract

The shared Source owns a real Native lease. Its actual Lua worker must enter a controlled gate and have its original JoinHandle registered. Only a successful dispatch permits the deliberate Source panic. A separate flag distinguishes that panic from timeout, setup failure or a disconnected test gate. The outer owner then actually joins before the first Native reopen attempt. Assertion unwind releases the Source gate before sending Stop or joining.

The reactor control observes only the real `try_send( Run(Task) ) == Ok` arm through a one-shot, thread-local, test-only notification. Its harmless CLIENT ID requests identify records; a test-only getter releases the Registry lock before reading the notification slot. A replacement must use the exact vacated slot. Successful PING alone cannot prove this because the parent can grow its slot table.

## Planned two-arm gate, not results

| Exact selector | Common-parent expectation | Required counterexample marker |
|---|---|---|
| `script::work::ownership_tests::accepted_task_source_panic_returns_socket_permit_claim_and_one_completion` | fail after accepted Task, intentional Source panic, actual join, socket and Permit release | `LUA_TASK_OWNER_COUNTEREXAMPLE accepted-source-claim-not-returned` |
| `script::work::ownership_tests::accepted_task_source_panic_recycles_exact_reactor_slot_and_keeps_other_peers` | fail after the same prerequisites and an ordinary peer's successful PING | `LUA_TASK_OWNER_COUNTEREXAMPLE reactor-source-claim-not-returned` |
| `script::work::ownership_tests::abandoned_receiver_returns_task_through_poison_without_clearing_poison` | fail after successful send, non-unwinding receiver Drop, socket and Permit release | `LUA_TASK_OWNER_COUNTEREXAMPLE abandoned-receiver-claim-not-returned` |
| `script::work::tests::old_worker_unwind_does_not_release_a_later_claim` | pass; the previous worker's final unwind must preserve a new claim | none; `LUA_TASK_OWNER_BAD_GENERATION` indicates an invalid candidate |

The third control requires `replication` only to reuse the existing Wake test accessors. Its receiver Drop occurs outside an unwind; the control does not depend on triggering a recursive panic or process abort. It preserves poisoned-state evidence and expects ordinary `Completions::take` to retain its existing poison behavior. The fourth reuses the actual existing WorkerPanic pause point, with no new production synchronization. The candidate must pass all four with identical shared test bodies. A nonzero exit, timeout or setup panic without the exact precondition line and expected marker is **not** a qualifying common counterexample.

## Next action

Add one Task-owned claim guard and one Task-owned cancellation guard after its Connection and Permit fields, with no Task Drop body and no receiver drain. Rejected tasks must disarm cancellation before being returned to the reactor's existing direct slot reclamation. Accepted abandoned tasks must clear their unique claim and enqueue exactly one slot-only cancellation in the original completion container, using poison recovery and terminal wake only for cleanup. Normal completion must disarm cancellation and release the claim exactly once before an old task can destruct after a new claim. Ordinary command admission, command execution, the original completion Mutex/Vec allocation and shutdown sequencing remain outside this leaf.

Only rustfmt parsing and bounded source/diff/manifest checks are authorized here. Root will schedule the exact common/candidate controls after source freeze; no Cargo, native compilation, protocol experiment, old artifact download, benchmark or publication occurs in this worktree.
