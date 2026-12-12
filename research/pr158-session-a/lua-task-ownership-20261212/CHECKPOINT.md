# A: accepted Lua Task ownership

- Status: Task ownership in an unexecuted typed-start composition; **HOLD / uncompiled / unexecuted / unpublished**. No performance result.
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

## Verified independent eager prerequisite

[CI run 48942068434](https://github.com/nazozero/nazo-state/actions/runs/48942068434), job `150529156510`, attempt 1, passed on public common `3870f84a307185ea976bf6b4e1e669ce83029dc7` / fix `b0f9f2371c441639e4c199aa22f83372d9d969ee`. The common produced the three exact qualified claim counterexamples plus the passing generation control; the fix passed all four, with zero timeout/stray/unrun/incomplete cases. Both used all features, O0/debug0/CGU128/LTO-off; this is a correctness gate, not default-release performance evidence. The original control identities were `7bf47a2a...` / `37531174...` as recorded above. This result does not cover the new first-dispatch fixture, typed startup or affinity correction. Existing logs/artifacts remain at that run and are not copied here.

## Typed-start composition common fixture

The immutable independent fix above is now publicly available as `b0f9f2371c441639e4c199aa22f83372d9d969ee`, exact tree `01c802de7ef8cb29e698c48d418ad451704d65ad` matching local `ad1317f8c9efc68bd4483b0bd40a58dfc54b7067`. This new common step changes only test fixtures, their call adapters and manifest/checkpoint records; the eager product is unchanged. The earlier control-file hashes and three expected counterexamples describe the independent `5c4eada2`/`ad1317f8` gate, not this composition pair. Here the four existing selectors must pass in both arms; no execution has occurred.

Both Source fixtures retain a typed Arc until actual dispatch Ok, immediately drop that fixture lease, and only then observe the real worker before permitting its intentional Source panic. The eager common configuration still calls real install. The typed candidate will configure without ensuring, then use a real borrowed ensure callback inside dispatch; its reactor adapter must invoke the production reactor/ensure path. The direct existing-channel adapter only bridges the changed dispatch signature. Assertion bodies, accepted observations, original PHASE strings, resource/slot assertions and actual join remain shared between these two arms.

Frozen common fixture/body identities:

- Ownership file: `3575a93f62f3702704d706fcaf6b805b084724e2f0592323c578f9c813a0addb`.
- Fixture prefix: `33105884228c77f9d4da3ad6da3ce4d057b68b904d3c9e245a80b2afb05a417b`.
- Original PHASE strings: `d08d0dbb3e99e1637634d2ac0ba6763398bc786c826e1a49d9f10dbed280bf23`.
- `accepted_task_source_panic_returns_socket_permit_claim_and_one_completion`: `7b5787306d2d67499f904582f00d6cd44e60aca9330d90534aa1ac7e16ae0de1`.
- `accepted_task_source_panic_recycles_exact_reactor_slot_and_keeps_other_peers`: `4e6f01ac48d9b824ca038ec2cf0a669ef5b3f2473f2fbd1638aec017a509bba4`.
- `abandoned_receiver_returns_task_through_poison_without_clearing_poison`: `b70234abffec546ec20317a9532313c704c4f7b70c69ed8bbda7053ca01d3d60`.
- `old_worker_unwind_does_not_release_a_later_claim`: `cc95e7856dea1c1a5c3f4310d11740677b9875b7f99ef906f114d61db07efdb1`.

The first-use source holder is test-only and is relinquished at the accepted-task boundary. It must not become a retained product source factory. The running public Task pair and frozen typed/affinity leaves remain unchanged. No Cargo, local experiment or publication is authorized by this common fixture step.

## Typed candidate adapter identity

The composition common is `c75550b1206f1d1df42e9cf240e50b9f990b847a` / tree `f204b36d8def2377b76a9caf9de9a52e8be58846`. The current candidate ownership file hashes to `b2cfdc13d8974fe27cb8476e9337882c99c51fbc80e042fc0786fe38f8de339a`; its fixture prefix is `63b3cc797f07032542ea84e66edbbc0c22193c76cebfd6179dfb8ef6ea939ece`. All four test-body hashes and the PHASE-string hash above match this common exactly. Only configuration, direct typed dispatch, the existing-channel signature bridge and the production-reactor startup callback differ in that prefix.

Candidate configuration asserts that both worker and sender remain absent and emits `LUA_TYPED_SOURCE_CONFIGURATION worker_absent=true sender_absent=true`. The first real dispatch must call production ensure; the reactor fixture uses a temporary Cell-held Arc only to supply that borrowed callback, and relinquishes it before dispatch completes. The main fixture retains its own lease until the actual accepted notification, then drops it before observing Source or joining. This temporary test representation is not a product factory or a replacement for real Source/JoinHandle ownership. The new common/candidate pair is still uncompiled and unexecuted; the earlier eager gate is not inherited as its result.
