# A: native exit witness and cold reaper integration

- Integration base: `d279b9c36d7313c5ea43032fa37c22202f5b9a46`, tree `df922c76a72769c71e40581330b5e415e36b6998`.
- Latest PR delta: `bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68` -> `f1b59373a5bdf80f66356704ddfb9b82a5a06b51`; local `cfaf6c867e0e028d41073157a6657a5a4297c06f` has the exact same tree. Imported the delta without replacing existing terminal/Owner/Lua/Queue changes; recomputed only affected manifest entries.
- Native exit witness: `9a50f1eed91fd70171d8154b8912ecae8b4aac71`; `thread_exit.rs` and `thread_exit/tests.rs` are exact Git blobs.
- Cold reaper: `36833583baa3147f37a2c96b219f9c68a8eae96e`; `reaper.rs` and `reaper/tests.rs` are exact Git blobs.
- Status: the new PR/reaper-order combination is static only and uncompiled. No Cargo, runtime, benchmark, or publication was performed for this edit. Prior minimal correctness results below do not validate it or the default full-feature build.

## Prior exact-source minimal gate

- `d279b9c36d7313c5ea43032fa37c22202f5b9a46` / tree `df922c76a72769c71e40581330b5e415e36b6998`: Rust 1.100.0, O0/debug0/CGU128/LTO-off, `--no-default-features --lib`; actual service codegen and test profile are recorded in the receipt.
- `/workspace/scratch/4d4e8a4886fb/lifecycle-o0-build-lifecycle-d279-minimal-r1.json`: 2 GiB disk preflight blocked; no compile and 0 tests.
- `/workspace/scratch/4d4e8a4886fb/lifecycle-o0-build-lifecycle-d279-minimal-r2.json`: minimal-only disk budget 1.5 GiB; build 35.038 s; Owner error controls 2/2, terminal controls 6/6, turn controls 6/6, total 14/14 with 0 timeouts. Source and ELF remained unchanged. ELF SHA256 `42138db2fd9ba0645e4f7c2bbcce4f4bd83561d7042da721e7524550f8b37709`. Receipts and original logs remain in place; no duplicate archive is added.

## Integration boundary

Both modules and the inline `Waiters.reaper` field use `cfg(any(replication, cluster))`. Reaper's derived Default contains an empty OnceLock and a closed flag; it adds no Arc allocation, heap allocation, or worker startup. F will use the existing Weak<Waiters>. No registration or activation call is introduced here, and no ordinary command path calls the new owner. Inline layout and compiled code do change; no zero-cost performance claim is made.

The outer runtime keeps its strong Arc<Waiters>, and therefore its module owners, through Reaper's actual join. Outside the network scope and EngineSource callbacks, the order is:

1. Complete permanent admission drain and leave the network scope. Close Lua's final mailbox; actually join shutdown, Failover, persistence, time-series/search queues, Sentinel, and Lua.
2. Permanently request Follower and Cluster stop, retaining the existing early Cluster stop. These calls must seal production/notification admission; they are not actual worker exit.
3. Permanently stop Reaper callbacks and perform its actual join, then perform Cluster and Follower terminal joins for all remaining workers and payloads.

Early receiver revocation remains in request_stop. It does not substitute for permanent closure or join: a cancelled FAILOVER can still restore role before its worker exits. Existing terminal admission, UNPAUSE, FULLRESYNC, Lua phase, and SAVE-failure behavior is unchanged.

## Required F contract and unresolved boundaries

- The base already references `Cluster.request_stop/join` and `Follower.request_stop/join_receivers`, but their implementations are not present. No stub or old unbounded Receiver/Cluster Vec candidate is added. Compilation and the producer-quiescence proof remain pending those implementations.
- The new F containers are not public. Recheck that request_stop seals spawn and late retirement notifications under the appropriate gate, including an already-started notifier's post-seal recheck; merely placing stop before Reaper.join does not establish that proof. Normal-running NotConnected remains a fault. Terminal join and normal retired callbacks need one unique handle-claim protocol; no live handle may be dropped or completion published while another claimant owns it. Cluster full join now follows Reaper's actual join; module joins still owe native managers/dynamic workers, including TLS.
- Source review of `d279` and public Cluster `370df30ce9d53362145e9ba7799b08877d260970` found background role publication inside Follower.with_service_transition, which holds the same control drained by permanent admission. The public Cluster stop/join/worker destructors do not restore Follower roles; Sentinel uses TCP commands rather than a direct Follower reference. Failover still requires its real join before Follower closure. This is a source-level ordering argument, not validation of the unpublished F containers.
- Sentinel joins its monitor before script cleanup. A script reap error retains unreaped Child ownership and leaves joined=false; it is not evidence that all child processes exited. Monitor completion and closed script admission do remove in-process producers. Errors must remain visible; this integration adds no retry loop or fallback claim.
- Owner.attempt retains every original io::Error with its cleanup name; the number of records is bounded by the actual failed cleanup calls. It neither formats errors nor discards a later error between joins. After all join attempts, finish disarms the Owner, releases the RefCell borrow, and formats the first failure. Main-result error kind and first-cleanup priority are preserved. Worker/payload panics remain retained as before; arbitrary destruction can still panic after all cleanup attempts, and recursive double-panic behavior is not claimed safe. The two controls passed only on the prior d279 minimal source identified above.

## Next gates

After F's private API integration, run the frozen thread_exit and reaper controls, both runtime::owner::tests error controls, and the combined runtime/failover/Cluster/Sentinel/Lua terminal controls on one exact source identity. Preserve failed-SAVE retry and late FULLRESYNC/UNPAUSE terminal controls. Independent source-leaf receipts do not validate this combination. Manifest edits are limited to these imported and changed paths; existing entries remain byte-preserved.
