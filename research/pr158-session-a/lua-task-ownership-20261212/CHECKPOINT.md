# A: accepted Lua Task ownership

- Status: independent ownership fix over frozen common controls; **HOLD / uncompiled / unexecuted / unpublished**. No performance result.
- Product parent: `91f726d6cdacb2f4f89d44250d5e31c700a3e671`, tree `657359ee42a4f88aced51f655935b59cb4bd14f4`.
- Common-control commit: `5c4eada2ca33ec53653f78d09af0c87571eee5b3`, tree `d73f05deb5340e4b52f13055afe9769515928afc`. Its eager product behavior is unchanged; the only production-file additions are conditional test observations. The new ownership test file is byte-identical in this fix, SHA-256 `7bf47a2a9a54686eb006a23bfe1b73d4b71c886380b01af2cbdbc76baf29ff18`. The separate old-worker/new-claim control body is also identical, SHA-256 `37531174b0322e807ca320c0d6dcb5ec3098415c23a80e3e790890138239df0c`.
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

## Product change and costs

`Task` now owns claim and cancellation guards after its Connection and Permit fields. It has no Drop body and is not destructured into differently ordered locals. An abandoned accepted Task first relinquishes its transport and Permit, then clears its unique claim, then publishes one `Completion::Cancelled { slot }` through the original completion Mutex/Vec and uses the existing terminal wake outside that lock. Cancellation alone recovers poison; normal push/take retains its prior poison behavior.

Missing-sender and try_send rejection disarm the cancellation before any error formatting or Task destruction. Their caller remains the sole direct slot reclaimer; no fake completion is emitted. Claim release first disarms its guard, then publishes `false`, and replaces the old duplicate Task-path executor releases. A normal Finished record still owns the live connection, Permit and original Result. Its publication disarms cancellation before releasing the claim; a caught execution panic still closes the receiver while it owns that claim and then resumes the same panic for the outer real join. Four old test call sites only unwrap the new Finished enum variant; their original assertions and payloads are unchanged, including excluded cases that are not run here.

The reactor consumes slot-only cancellation by returning exactly that slot and calling the existing client waiter wake. It does not synthesize a command reply or continue a failed connection. Other peers retain the original loop. No Waiters/Source strong owner, new registry, receiver drain, worker history, lazy completion container or shutdown state is introduced.

This is a correctness prerequisite with a real cost: each Lua offload clones the existing busy Arc into its Task, carries two armed bits and uses an enum completion representation. Layout, first-use latency and Lua throughput remain unmeasured. GET/SET qualification and command dispatch are untouched; the existing per-reactor empty completion-container path is retained. These facts do not establish zero cost in the default binary.

## Next action and boundaries

An independent source-only review accepted the common tree and the four Rust deltas in code-only tree `3481ef25e4c6a5f246f2efea1a44951fdd8de282`. This freeze preserves those four blobs; only this checkpoint and its manifest records were subsequently updated. This is not compilation or behavior evidence.

Run only the scheduled exact common/candidate controls before composing with typed startup. The frozen Source fixtures observe the worker before dispatch because this pair deliberately retains eager installation. A subsequent lazy-start common gate must move that observation after the successful dispatch and before the deliberate Source failure; a lazy worker's absence before first use is not a qualifying timeout or counterexample. The typed affinity intersection correction is another separate pending leaf, not part of this fix.

Only rustfmt parsing and bounded source/diff/manifest checks are authorized here. Root will schedule the exact common/candidate controls after source freeze; no Cargo, native compilation, protocol experiment, old artifact download, benchmark or publication occurs in this worktree.
