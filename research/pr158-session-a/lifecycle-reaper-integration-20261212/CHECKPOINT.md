# A: native exit witness and cold reaper integration

- Original integration base: `d279b9c36d7313c5ea43032fa37c22202f5b9a46`, tree `df922c76a72769c71e40581330b5e415e36b6998`.
- This increment starts at local `ef942b014281f497aeff7537e0eed9ab0ae2b5b6` / public `cdd51ee3bf1f5d028f76d96b339f88d78322f51c`; both have exact tree `16b32904610a4e939db301ad2475c67d4176a85d`.
- Latest PR delta: `bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68` -> `f1b59373a5bdf80f66356704ddfb9b82a5a06b51`; local `cfaf6c867e0e028d41073157a6657a5a4297c06f` has the exact same tree. Imported the delta without replacing existing terminal/Owner/Lua/Queue changes; recomputed only affected manifest entries.
- Native exit witness: `9a50f1eed91fd70171d8154b8912ecae8b4aac71`; `thread_exit.rs` and `thread_exit/tests.rs` are exact Git blobs.
- Cold reaper: `36833583baa3147f37a2c96b219f9c68a8eae96e`; `reaper.rs` and `reaper/tests.rs` are exact Git blobs.
- Status: the fixed-Failover/conservative-order combination is static only and uncompiled. No Cargo, runtime, benchmark, or publication was performed for this increment. The independent limited results below do not validate this combination or the default full-feature build.

## Fixed Failover source and limited evidence

- Applied explicit `d761c5ad9529f9e4d0351a5d01f1831509f69bd3` -> common `9d3c7670ff6a80608994f88696addc40981cf8e3` -> product `9e7f18eb17a1ce6fc5880c7584dad6c6dd91be98` diffs. Cancellation preserves the SWITCHING fact in the existing phase atomic, so a determined switching error still restores primary role after owner stop.
- Common `failover/cleanup_tests.rs` remains byte-identical, SHA256 `9aea3a5b4d15e27a4ebb092c45428428ffd7f58bbcf6c24c37457716932464d8`; the three new phase controls are exact product blobs. Original owner/lock test files remain byte-identical. The only overlap kept A's request_stop comment about early transport revocation and role availability until actual join; the whole failover.rs blob is therefore not identical to 9e. Product logic otherwise matches exactly.
- Original common negative: commit `145e66dd4c09fd36a6fe0f74d7defe043a1988b9`, `research/pr158-session-f/resume-20261212/fixed-failover-cleanup.{json,log}`; [F negative judgment](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7643695543). Evidence is referenced in place, not copied or rerun.
- F reports candidate common control plus three phase controls 4/4 under replication/O0 in [7644163229](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7644163229), 2026-12-12 04:13:18 UTC; preceding [source freeze](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7644093668). No new candidate receipt commit was supplied, so none is guessed here. These Memory/local-state fixtures start no protocol worker, receiver or socket and do not prove Native reopen. The imported F READMEs preserve their earlier pre-execution status; this later report has only the stated scope. Prior d761 results for the original controls do not validate the modified combination.

## Prior exact-source minimal gate

- `d279b9c36d7313c5ea43032fa37c22202f5b9a46` / tree `df922c76a72769c71e40581330b5e415e36b6998`: Rust 1.100.0, O0/debug0/CGU128/LTO-off, `--no-default-features --lib`; actual service codegen and test profile are recorded in the receipt.
- `/workspace/scratch/4d4e8a4886fb/lifecycle-o0-build-lifecycle-d279-minimal-r1.json`: 2 GiB disk preflight blocked; no compile and 0 tests.
- `/workspace/scratch/4d4e8a4886fb/lifecycle-o0-build-lifecycle-d279-minimal-r2.json`: minimal-only disk budget 1.5 GiB; build 35.038 s; Owner error controls 2/2, terminal controls 6/6, turn controls 6/6, total 14/14 with 0 timeouts. Source and ELF remained unchanged. ELF SHA256 `42138db2fd9ba0645e4f7c2bbcce4f4bd83561d7042da721e7524550f8b37709`. Receipts and original logs remain in place; no duplicate archive is added.

## Integration boundary

Both modules and the inline `Waiters.reaper` field use `cfg(any(replication, cluster))`. Reaper's derived Default contains an empty OnceLock and a closed flag; it adds no Arc allocation, heap allocation, or worker startup. F will use the existing Weak<Waiters>. No registration or activation call is introduced here, and no ordinary command path calls the new owner. Inline layout and compiled code do change; no zero-cost performance claim is made.

The outer runtime keeps its strong Arc<Waiters>, and therefore its module owners, through Reaper's actual join. Outside the network scope and EngineSource callbacks, the order is:

1. Complete permanent admission drain and leave the network scope. Close Lua's final mailbox; actually join shutdown, Failover, persistence, time-series/search queues, Sentinel, and Lua.
2. Repeat Cluster request_stop and actually join Cluster while Reaper remains alive and Follower is still available. The existing early Cluster stop remains in place.
3. Permanently request Follower stop, sealing new receivers and retirement notifications. Stop does not establish actual receiver exit.
4. Stop Reaper and perform its actual join, then perform Follower's actual terminal join for all remaining workers and payloads.

Early receiver revocation remains in request_stop. It does not substitute for permanent closure or join: a cancelled FAILOVER can still restore role before its worker exits. Existing terminal admission, UNPAUSE, FULLRESYNC, Lua phase, and SAVE-failure behavior is unchanged.

## Required F contract and unresolved boundaries

- The base already references `Cluster.request_stop/join` and `Follower.request_stop/join_receivers`, but their implementations are not present. No stub or old unbounded Receiver/Cluster Vec candidate is added. Compilation and the producer-quiescence proof remain pending those implementations.
- The new Cluster container is not integrated. F's required no-cycle contract while Cluster terminal join overlaps the live Reaper is: the normal callback uses terminal.try_lock rather than waiting for that lock; after stop it returns Idle; terminal and normal paths share a unique handle claim and preserve ownership while another claimant runs; normal callbacks retain arbitrary panic payloads rather than destructing them. These conditions, plus strong module ownership retained by Waiters through Reaper.join, are integration prerequisites, not a completed test of an absent container. Request_stop must also seal spawn and late retirement notifications, including already-started notifiers. Normal-running NotConnected remains a fault.
- The earlier `d279`/public Cluster `370df30ce9d53362145e9ba7799b08877d260970` review covered role publication under the drained control gate, not every in-flight strong-reference or thread-lifecycle dependency. F's dependency argument requires Cluster actual join before permanent Follower stop. The former Follower-stop -> Reaper-join -> Cluster-join order is superseded; its narrower role-publication argument is not a full quiescence proof.
- Sentinel joins its monitor before script cleanup. A script reap error retains unreaped Child ownership and leaves joined=false; it is not evidence that all child processes exited. Monitor completion and closed script admission do remove in-process producers. Errors must remain visible; this integration adds no retry loop or fallback claim.
- Owner.attempt retains every original io::Error with its cleanup name; the number of records is bounded by the actual failed cleanup calls. It neither formats errors nor discards a later error between joins. After all join attempts, finish disarms the Owner, releases the RefCell borrow, and formats the first failure. Main-result error kind and first-cleanup priority are preserved. Worker/payload panics remain retained as before; arbitrary destruction can still panic after all cleanup attempts, and recursive double-panic behavior is not claimed safe. The two controls passed only on the prior d279 minimal source identified above.

## Next gates

After F's private API integration, run the frozen thread_exit and reaper controls, both runtime::owner::tests error controls, the unchanged fixed-Failover owner/lock controls plus the four state/cleanup controls, and the combined runtime/failover/Cluster/Sentinel/Lua terminal controls on one exact source identity. Preserve failed-SAVE retry and late FULLRESYNC/UNPAUSE terminal controls. Independent source-leaf receipts do not validate this combination. Manifest edits are limited to these imported and changed paths; existing entries remain byte-preserved.
