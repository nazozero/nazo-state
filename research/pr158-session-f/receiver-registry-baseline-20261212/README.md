# F receiver registry: lifecycle correctness baseline — resource gate HOLD

- Base: `e26a002ed7924a652546b7f32c619375ade291e0`.
- Branch: `research/pr158-session-f-receiver-join-20261212`.
- Decision: **NOT ADOPTED; NOT READY FOR INTEGRATION.** A may compose this leaf
  only to investigate outer-owner shutdown and Native reopen correctness.
- Resource counterexample: one Entry is retained for every successful receiver
  spawn until terminal join, even after that receiver exits or `NO ONE` returns.
  The Vec and completed-handle metadata therefore grow with reconfiguration.
  This intentionally unbounded registry is not a throughput/memory improvement.

## Candidate scope

`configure` checks permanent `closed` before same-target return and reserves one
Entry before changing role/spawning. Start returns the real JoinHandle; its
publication remains under the existing apply lock, including metadata poison.
No ordinary replication frame changes. Existing source/View ownership and the
2-second connect / 250-ms retry behavior remain unchanged.

`revoke_receiver` remains nonpermanent. `request_stop` permanently closes new
configuration and revokes epoch/socket/client without joining or changing role
and resume metadata. The outer owner must first permanently fence/drain service
admission. Neither entry point may be called holding active/history/control/
storage or replication work locks needed by a receiver.

`join_receivers` is external-owner-only, also requests stop, and serializes
terminal callers. It retains all ThreadIds through actual joins, releases all
work locks while waiting, joins remaining generations after a worker panic, and
keeps terminal failure sticky. IDs are checked behind apply before taking the
terminal gate, closing the spawn-before-publication self-join window. No TLS
marker, reaper, successor join chain, native unsafe code or background pool.

Panic payloads stay in preallocated Entries until every thread has joined; their
Drop runs after the terminal gate is released. A payload Drop that panics may
unwind the caller after resource cleanup; failure remains sticky. Late-TLS
`thread::current()` failure is rejected before locking in unwind builds; this
does not promise panic recovery for abort builds.

## Candidate-only oracles

Module: `replication::follower::receiver_owner_tests`.

1. `all_generations_and_concurrent_terminal_callers_wait_for_tls`
2. `panic_still_joins_later_receivers_and_drops_payload_outside_terminal_gate`
3. `receiver_body_and_tls_cannot_self_join_but_other_owners_can_join`
4. `failed_spawn_preserves_previous_receiver_owner_and_role_rollback`
5. `poisoned_work_and_terminal_locks_still_revoke_and_join_without_unpoisoning`
6. `worker_poison_before_spawn_publication_does_not_lose_its_handle`
7. `real_handshake_stop_releases_source_before_join_finishes_tls`

These use real threads, controlled TLS destructors and actual joins. The last
test uses production initialize/receive, a real loopback PING, Memory and source
Drop. They do not claim whole-serve teardown, Native durability/reopen or a
bounded receiver registry. No fabricated parent API/stub was introduced; the
existing e26 receiver-revocation oracle remains the preceding real baseline.
One existing role-order fixture now returns and cleans up a real empty worker
to match Start's ownership-bearing return type.

## Evidence and next actions

Only static work performed here: `git diff --check` passed; formatting used
`/workspace/scratch/f24e11454917/toolchain/rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin/rustfmt`,
`rustfmt 1.11.0-stable (20ddd01716 2026-11-25)`, exit 0, with
`--edition 2024 --config skip_children=true`. This formatter is not the pinned
Rust 1.100.0 build toolchain. Source manifest updates are limited to this leaf's
changed/new files; sparse historical entries remain intact.

No compile, test, load, CI run or push was performed. Root must run the listed
oracles under the isolated resource gate and arrange A's composition checks.
The separate A/F terminal-wake poison leaf is **not yet composed here**; the
inherited client-wake failure boundary is not claimed fixed by this registry.
Production adoption remains HOLD pending an independently validated bounded
handle reclamation design and equivalent configuration/NO ONE semantics.
