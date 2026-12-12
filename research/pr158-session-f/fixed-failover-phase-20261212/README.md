# F: fixed Failover cancellation preserves switching cleanup

Review candidate based on public common
`9d3c7670ff6a80608994f88696addc40981cf8e3`.
This diff has not been compiled or executed. The original thirteen A controls
remain byte-identical; their earlier d761 evidence does not validate this tree.

The existing phase atomic now holds two independent facts: SWITCHING (`1`)
records a role transition, while CANCELLED (`2`) stops further work. Stop,
ABORT, spawn failure and owner-exit cancellation preserve the switching bit.
Every production cancellation check tests its bit. `begin_switch` keeps its
existing active-lock revalidation and store, so a stopped WAITING attempt cannot
be revived. Error cleanup tests the switching bit; a successful result still
preserves the target. ABORT rolls back an already switched role immediately and
leaves the fixed owner reusable. No new atomic field, heap owner or queue is added.

The common oracle remains unchanged:

`replication::failover::cleanup_tests::switching_error_fixed_before_stop_still_clears_target`

Common file SHA-256:
`9aea3a5b4d15e27a4ebb092c45428428ffd7f58bbcf6c24c37457716932464d8`.

Three additional exact controls under `replication::failover::phase_tests`:

- `successful_switching_result_survives_owner_stop`
- `waiting_owner_stop_prevents_late_begin_switch`
- `abort_rolls_back_switched_role_before_attempt_cleanup`

They use Memory, direct Attempt state, and the common fixture's existing no-op
Start setter. No bind, initialize, worker, socket or frame is exercised. Target,
role, active-slot and pause observations are captured before fixture cleanup;
the ABORT control also observes rollback before `finish_attempt`. Explicit
fixture cleanup completes before result assertions. These controls establish
only local state/cleanup semantics, not production worker or native reopen proof.

The service must still join Failover before permanently fencing Follower, so
pending error cleanup can call `configure(None)`. Cleanup's active-lock scope,
Result lifetime and admission-resume order are unchanged.

Formatter: the existing stable rustfmt at
`/workspace/scratch/f24e11454917/toolchain/rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin/rustfmt`,
edition 2024 with `skip_children=true`.
