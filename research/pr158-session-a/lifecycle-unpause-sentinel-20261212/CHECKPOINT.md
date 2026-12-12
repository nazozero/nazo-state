# A: lifecycle UNPAUSE and Sentinel integration

- Integration base: `3ac585cf0f0873455f774f2dccdeeb540d58886c`.
- UNPAUSE: explicit `320c490e56b1dcd6e3acc495cada24bfa1208755` -> `bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68` diff, including its unchanged common turn oracles and existing source/ELF receipts.
- Sentinel common oracle: explicit `85a30ce4b1da2fc81a45568b740a4a4c814553c7` -> `3990a9236c8ab3d3885eebe5b6901f154c61769a`; product: `3990a9236c8ab3d3885eebe5b6901f154c61769a` -> `d0e03838e42fae601d0c86b2172c8c4696b759e4`.
- Status: static integration only; combined compilation, correctness, and performance are pending. The imported independent receipts do not validate this combination.

## Preserved boundaries

- The only merge conflict was adjacent `lib.rs` module declarations. Both A's `worker_queue` and the upstream `turn_admission_tests` are retained.
- A's permanent `control: Mutex<bool>` latch, its `if *control` admission rejection, terminal drain/close, Lua stop/join, shutdown owner, and persistence owner remain in place. Resume ignores client pause only; it still checks transition and passes through the cold latch.
- The existing terminal assertion additionally exercises Resume with classified/unclassified admission and both interrupt values. This is the only adaptation to a prior independent test body.
- Existing UNPAUSE controls retain controller-contention, Lua PENDING/RUNNING/BUSY, and FINISHING/failure-resume boundaries. No command CPU or diagnostics contract is changed here.
- Sentinel's common real-script/panic-payload oracle is byte-identical to `3990a923`; its final lifecycle implementation is byte-identical to `d0e03838`. Script reap and terminal publication precede panic-payload destruction, outside the owner mutex.
- The prior FULLRESYNC late-publication gate and A's guarded `background_transition` are retained. No F resource-HOLD Vec/Cluster candidate is added.

## Necessary combined controls

- `turn_admission_tests` with full features and replication/no-Lua, preserving the existing frozen oracle definitions.
- `client::pause::terminal_tests`, including the added Resume assertions, late shutdown/failover restoration, poisoned Exclusive cleanup, and failed finishing SAVE restoration.
- `sentinel::scripts::lifecycle_tests::monitor_panic_payload_follows_script_reap_and_terminal_publication`, plus existing Sentinel owner/script lifecycle controls.
- Existing A runtime/Lua/shutdown/persistence owner and F FULLRESYNC positive controls on the combined source identity. Do not repeat already-observed independent negative controls solely because this integration exists.

Next: root schedules the combined correctness gate. No Cargo invocation, benchmark, push, or adoption is performed by this integration step. Manifest updates are confined to changed or newly imported paths; unrelated historical entries are preserved.
