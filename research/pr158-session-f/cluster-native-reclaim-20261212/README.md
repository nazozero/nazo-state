# F: Cluster native-permission reclamation

F source/static checkpoint, 2026-12-12 04:01:26 UTC. **HOLD: not compiled,
executed, performance-tested or published by this author.** Root owns the next
isolated gate and publication; this is not final A service integration.

## Exact inputs

- Cluster baseline: `370df30ce9d53362145e9ba7799b08877d260970`.
- A exit witness: `9a50f1eed91fd70171d8154b8912ecae8b4aac71`; the two witness
  source files are copied unchanged by root, not a new platform implementation.
- A cold reaper: `36833583baa3147f37a2c96b219f9c68a8eae96e`; its two source files
  match A's local `ab9e76c` that root copied unchanged into this composition.
- A provisional/WeakWaiters contract: [7643475335](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7643475335).
- A publication: [7643587207](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7643587207).
- Existing platform evidence: [48923064486](https://github.com/nazozero/nazo-state/actions/runs/48923064486).
  Root verified it; this leaf neither reruns it nor treats it as module acceptance.

## Implemented decision

Dynamic incoming/outgoing factories keep the original capacity reservations,
duplicate suppression, timeouts and retry boundaries. The existing registry
owns each provisional handle/ThreadId before child capture can fill its slot;
only successful capture admits the body. No per-worker capture channel is used.
Registration is lazy, every real dynamic spawn checks Reaper activation, and
notification uses WeakWaiters. The shared callback owns no Source/View.

Normal and terminal consumers share one terminal mutex. Only an exact native
`Exited` permission consumes the original handle via standard join. Successful
entries are removed; pending capture and retired/native-Running entries retry.
Cursor scans are bounded by the callback's initial population. Vec capacity is
retained at its observed high-water size, not asserted to be zero.

Capture/probe/notification faults and panics close further dynamic admission.
The original handle or joined panic payload remains owned until terminal cleanup.
Two fixed managers have no witness; their existing Owner is borrowed by an
unwind-only guard. Accept's initialized sender is a later local, so setup panic
closes the parent's ready channel before the guard waits for Startup's registry.

`STOP | FAULT` uses one AtomicU8; I/O `check` still performs one Acquire load.
Rollback clears only STOP. A fault arriving after the clean-reset decision is
retained and reported. Closed notification is excused only after a permanent
module seal, including a race after the initial notification check.

## New exact controls

Prefix: `cluster::bus::lifecycle::reclaim_tests::`

1. `normal_dynamic_history_is_reaped_while_fixed_managers_remain_owned`
2. `retired_tls_keeps_its_handle_without_holding_later_retirements`
3. `provisional_identity_survives_terminal_taking_the_pending_handle`
4. `capture_and_probe_failures_fence_without_consuming_original_handles`
5. `external_fault_latch_survives_the_actual_startup_reset_interleaving`
6. `fixed_manager_panic_closes_ready_before_fault_and_joins_all_managers`
7. `late_closed_notification_rechecks_permanent_seal_and_binding_stays_weak`
8. `cold_join_panic_payload_waits_for_all_terminal_native_joins`

All new controls use local threads/TLS/state; typed outgoing target identities
do not open sockets. Error injection cannot fabricate Exited. The defensive
cold-join panic control uses a genuine captured standard handle, without the
production panic guard, to reach that branch. The existing eleven lifecycle
controls retain their assertions; fixture changes only supply the real shared
reaper or the old explicit native launcher. No old protocol control is expanded.

## Acceptance still required

Root: compile once in its isolated window, run the eight new exact controls plus
the eleven retained controls, and the affected Cluster regression group with an
external per-command hard deadline. No test was run for this checkpoint.
Reaper/witness upstream gates are inherited, not duplicated. The source manifest
is updated only for changed/new files; sparse omitted historical entries remain.

A: retain strong Cluster ownership through reaper join; stop producers and
respect the Failover-before-Follower cleanup dependency. Permanent module seal
must precede reaper stop; native joins and payload disposal remain outside work
locks. The root-supplied runtime bind/mod/Waiters field do not establish the final
outer service termination ordering. Arbitrary live TLS has no hard lifetime or
memory bound, and sticky Err does not certify arbitrary payload disposal.
