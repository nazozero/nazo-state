# F: receiver normal reclamation candidate

Status: source candidate, **not compiled or executed by F's implementation agent**.
This commit does not establish production adoption, performance, or integration
of A's outer public-serve terminal owner.

## Provenance

- Base: `8874856a7386eeb42de824a9d43b354db39e2417`.
- Shared native witness: `9a50f1eed91fd70171d8154b8912ecae8b4aac71`.
- Shared cold reaper: `36833583baa3147f37a2c96b219f9c68a8eae96e`;
  root supplied the identical frozen local `ab9e76c` bytes before publication.
- Root combined shared helper files plus the gated lib/session declarations.
  This leaf changes no shared helper implementation or platform probe.

## Adopted source decisions

- One private ReceiverOwner replaces the old registry. Its Arc and the shared
  reaper registration are lazy on the first real receiver demand. The owner
  stores only Weak<Waiters>; the cold callback holds no Source/View/Waiters.
- Every dynamic start checks shared reaper health. The parent reserves capacity
  and publishes the original handle/ThreadId under one registry gate. Worker
  capture is provisional, inline and before entering its source/work body.
- No per-generation channel or additional Arc allocation is introduced. Worker
  entry/retirement updates its inline record by the actual ThreadId.
- Only ExitProbe::Exited permits normal standard join, outside working locks.
  Pending capture and retired Running remain pending; completed entries are
  removed in reverse order without shrinking reserved Vec capacity. The same
  gate serializes normal and terminal handle consumption; IDs survive real join.
- Capture/probe/notification failures and worker panic fence new Some(target)
  configurations. None role cleanup remains permitted until global service
  close. Every real handle and arbitrary panic payload remains owned; cold
  reclamation never disposes of a panic payload.
- The first original error has one exceptional Arc allocation for a once-only
  diagnostic outside work/registry/join locks. Later errors remain inline.
  Parent publication only records failed notify; worker bootstrap reports it
  after the publication gate opens. Retirement reports after source captures
  drop. Panic payloads are never formatted.

## Contracts and limits

An OS spawn may return successfully before capture later fails. That failure is
reported asynchronously and is not disguised as synchronous spawn Err. Fault
backpressure, including an unavailable witness target, is an explicit change in
failure behavior. No fallback blocking join runs inside configure/history/control.

The outer owner must stop producers and actually join Failover before permanent
Follower stop, then seal modules before stopping/joining the shared reaper, and
finally actually join module workers. This leaf does not implement that outer
ordering. A late failed notify after module seal is not a new fault.

This removes history consisting of already exited workers. It does not impose a
constant bound on genuinely live/TLS-blocked threads, input faster than reclamation,
or scheduling delay. Each pass scans its initial length, and Vec capacity may
retain its concurrency high-water mark. No throughput/P99 claim is made.

## Pending exact controls

Prefix: `replication::follower::receiver_reap::tests::`

1. `retirement_waits_for_native_tls_then_reclaims_without_terminal_stop`
2. `normal_removal_preserves_reserved_capacity_and_accepts_later_generations`
3. `normal_and_terminal_use_one_consumer_and_keep_identity_through_join`
4. `capture_failure_or_panic_blocks_body_and_some_but_keeps_none_cleanup`
5. `unknown_and_wrong_owner_keep_handles_and_permanently_fence_growth`
6. `normal_join_panic_retains_payload_until_all_terminal_native_joins`
7. `late_notification_after_seal_is_not_a_new_fault`
8. `every_dynamic_start_checks_the_shared_reaper_health`
9. `unused_follower_never_allocates_a_receiver_owner`

All nine new controls use local ordinary threads/TLS/state. No new network or
protocol interaction is included. All seven inherited receiver-owner controls
remain: metadata access and Start fixtures were adapted; the panic control now
admits its later worker before releasing the earlier panic, respecting the new
immediate fault fence. Its original join/payload assertions remain. The inherited
transport control changes only fixture cleanup for the new shared reaper owner.

Static checks use rustfmt 1.11.0-stable (20ddd01716 2026-11-25), edition 2024,
skip_children=true, and git diff --check. Formatting is not compilation. Shared
witness/reaper evidence is reused, not rerun. Root owns the next isolated gate.
