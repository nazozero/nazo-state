# A runtime owner checkpoint — 2026-12-12

## Frozen local inputs

| Leaf | Local commit | Source tree |
| --- | --- | --- |
| Lua terminal + durable SHUTDOWN composition | ef4ecb0d09c18d19b40d5a70788065781c0499a2 | a599d8e608799199f6470c1094b3b615fc3c02a5 |
| Outer runtime owner | 003e7c4bd6cc3d627863cbb4b0abe2434868d7ec | 045551ff4bf0af0819cf087e2d4fb788951a4ed2 |
| Queue payload publication | c537b2b5064823f974a40007c178d88a36fe645e | 984aa18bcf6e671385abc32000bb6d884b47223d |
| Failover lazy owner | 24e8238252a2c54d9956bbd2927bcaf06a2e2bc7 | d956ce0c7f2ac8b753f9c1854f51060c889ca6cb |
| Failover payload publication | 1175528ebe99bd5a3ea91b9e64c5e7112b831f6f | 37018190d59aa8718a5771bee0311a4f7fb9e7e9 |
| Shutdown payload publication | 386cb20aa2052797b505e8f2827c2870c7a0ccea | 4e90beb051c026f70d783666ed58a7f50ce21da6 |

- Sequential local composition before the stop-order adjustment: 95870588791e9363df827425b4b93cc583f76106 / tree e7de9460870734655d624c14595555b11712cf06. Only the two Shutdown manifest entries conflicted; both were updated from actual merged files. No sparse manifest rebuild.
- e250ed93 adjusts the runtime contract: close the Lua registration fence and client transport, drain gate-only admission, cancel Failover, revoke receiver transport without permanently closing role configuration, and join Failover outside every network scope / EngineSource callback before permanent Follower stop. A refused handoff must still be able to restore the primary role. F production rollback oracle remains pending.
- Binding and single/multi-I/O owners retain two-phase cancellation / actual join. Closed registry traversal includes already-closed records. Ordinary command wake and successful/failed SHUTDOWN semantics remain intact.

## Evidence and boundaries

- Independent Failover 1175528e: actual Rust 1.100.0, all features, O0/debug0/CGU128/LTO-off. Build 91.376 s; 9 owner + original 4 lock cases passed, zero timeout. ELF SHA256 25a6898d8e2aa561e763094236e581137ae924ea92aa12ff690cfa081b087b4a. Receipt: /workspace/scratch/4d4e8a4886fb/lifecycle-o0-build-failover117-all-r1.json. Build and every exact test held heavy-lock inode 265119; source/ELF remained unchanged. This is correctness evidence, not default-release performance.
- Earlier 822c4c1f all-feature/O0 composition: 39 targeted cases passed; earlier 003e7c4b minimal runtime gate passed. Those receipts remain separate and do not establish this new composition.
- Composition e250ed9392f3a82c1520f75256f15ec4bb7d3ef1 / tree 0ef3e241bc0f3cbeea9d639498ac23ebacf70126: minimal O0 build 29.390 s, 16/16 exact cases passed (runtime 5, Queue 9, Shutdown payload 1, terminal activity drain 1), no timeout. ELF 2f350916f5575f39042774ae92103e107fb5202b31905ace4d6a3abd52177306; receipt lifecycle-o0-build-lifecycle-e250-minimal-r1.json in the same executor root.
- The same e250ed93 Lua-only attempt failed to compile, 0 tests: five lifecycle test calls required resp::command, whose cfg only enabled replication/timeseries; five consequent type errors followed. Original lifecycle-o0-build-lifecycle-e250-lua-r1.log/json are retained. c9b40cc3 enables that existing encoder only for Lua test builds; production feature boundaries and test requests are unchanged.
- Composition c9b40cc3abc3282d15e9ae3574411f049383fc7f / tree aacc3570d3360d5195bb5b4e5cdc26fc09bedb8e: Lua-only O0 build 22.381 s, 11/11 exact cases passed (runtime 6; queued/claimed infinite-script cancellation, before-install/duplicate-install ownership, late dispatch, queued task completion/permit, ordinary reversible shutdown), no timeout. ELF 3fb89589a50bae062b3fbfe7b9f4f16b533005c3018093875ff0c460585ba32c; receipt lifecycle-o0-build-lifecycle-c9b-lua-r1.json. Both combined gates used Rust 1.100.0, debug0/CGU128/LTO-off, one heavy-lock lifetime, per-test ELF SHA verification, and physically allocated 16 MiB reserve released before receipts. Neither is default-release performance evidence.
- F bounded receiver registry c03 and Cluster request_stop/join APIs remain pending / resource HOLD. F Sentinel panic-payload followup remains pending. No stubs, Vec-baseline adoption, or default full-feature runtime completion claim.
- Next: compose exact F APIs only after their leaf evidence and resource bounds close; validate the production refusal/rollback dependency and full-feature runtime. Preserve the independent Failover 13, minimal 16, and Lua 11 receipts without treating them as one common source gate. Parent runtime common oracle fe2a8fc remains for the later default parent negative, after the default candidate is runnable.
- No performance HOLD leaf or previously rejected candidate is included. PR publication and integration remain with session A root.
