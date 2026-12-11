# Neutral replay guard restoration handoff

Owner: Session F / replication_audit. This is a restoration checklist, not an
additional change to the shared capability tree. Root owns application after
Cluster hands that tree back. The separate core patch in this directory changes
none of the guards below.

Authority: A's [exact boundary approval](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7617163408),
actual comment time 2026-12-11 10:16:26 UTC, and root's explicit instruction to
retain every neutral replay guard. Local persistence recovery enters `Replay`
while installing snapshots. We are not claiming that removing TLS reads is safe
or measured to be faster.

## Restore these server files

All paths in this table are relative to `crates/nazo-state-server/src`.

| File / symbol | Restoration required |
| --- | --- |
| `engine.rs`, `Persisted::command_scope` | Use `crate::replay::replaying()` unconditionally to choose `transaction_replay_scope_with_publish`; remove the service replication feature conjunction. |
| `memory.rs`, `ByteStore::command_scope` | The same unconditional choice between physical replay scope and normal command scope. |
| `published.rs`, `Published::command_scope` | The same unconditional choice for `search_transaction_replay_scope_with_publish`. |
| `commands.rs`, `Adapter::native_bitmap_roaring` and `Adapter::native_lazy_expiry_enabled` | Restore the unconditional `!crate::replay::replaying()` guards. Native core replica policy is independent and remains delegated by the Engine. |
| `commands.rs`, `SETBIT` handling | Replay chooses the original unbounded replay limit without consulting the service feature. |
| `commands/bitmap.rs`, `BITCONVERT` handling | The internal replay verb remains admitted under the unconditional replay guard. |
| `commands/bitmap.rs`, `BITFIELD` offset validation and native maximum length | Both replay exceptions remain unconditional. |
| `commands/bitmap.rs`, `BITROAROP` handling and implicit roaring selection | Preserve the replay verb and suppress node-local implicit conversion during replay. |
| `commands/bitmap.rs`, numeric bit-offset helper | The original replay exemption from local configured byte limits remains unconditional. |
| `commands/json_edit.rs`, RESP2 reply-format check | Keep the original `!replaying()` exception. The separately gated replication effect rewrite remains replication-specific. |
| `commands/probabilistic.rs`, seeded command admission | Keep `seeded && !replaying()` without a service replication conjunction. Existing probabilistic feature gates remain. |
| `memory_controls.rs`, `over_limit`, `admit`, and `scoped_admit` | Each replay bypass is unconditional. Their history/effects owner operations remain replication-gated. |
| `pipeline.rs`, `Staged` native entry filtering | Restore `replaying() || live_deadline` so physical predecessors remain visible during replay. |
| `transaction.rs`, queued key classification | Restore unconditional replay guards for `BITROAROP`, `BITCONVERT`, `TOPK._ADD_SEEDED`, and `TOPK._INCRBY_SEEDED`. Keep the probabilistic gates on the last two. |
| `transaction.rs`, `Transaction::execute` scope choice | Off must still use `replaying()`, rather than `false`. The Primary owner is inspected only under replication. See the example below. |
| `transaction.rs`, `AtomicRows.replay` | Restore the field in every service build and initialize it from `replaying()` in `AtomicRows::new`. |
| `transaction.rs`, `AtomicRows::expired` | Restore the unconditional early return when `self.replay` is true. |
| `transaction.rs`, `AtomicRows::entry` and `AtomicRows::expire` | Restore `!self.replay` as the expiry condition; remove the feature-off `expirable = true` alternatives. |
| `transaction/scope.rs`, `ScopeRows::new` | Restore unconditional initialization of its embedded `AtomicRows.replay` field. |

For `Transaction::execute`, this retains the neutral guard while compiling out
the absent owner:

```rust
let replay_scope = crate::replay::replaying();
#[cfg(feature = "replication")]
let replay_scope = replay_scope || waiters.primary.active();
if replay_scope || self.commands.iter().any(/* original condition */) {
    // original execute_scoped call
}
```

## Already neutral; retain them

- `replay.rs` itself and its module declaration remain unconditional.
- `persistence.rs` snapshot loading still enters `crate::replay::Replay`.
- `rdb.rs` RESTORE already again uses unconditional `!replaying()` when deciding
  whether an expired incoming value is retained. Do not reapply the earlier
  feature conjunction there.
- Core `transaction_replay_scope_with_publish`, snapshot replacement, physical
  predecessor reads, and the core replay-scope regression tests remain unchanged.

## Do not undo legitimate replication gates

The `Session::replay_command` transport entry point, Primary/Follower/Failover
owners, role setters in the server Engine, history/effects capture, replica
authorization checks, write offsets, and acknowledgement timers remain
replication-specific. `Controls` uses of replay only to suppress an existing
Follower role check need no standalone replacement because the Follower itself
does not exist off. Restoration of neutral guards must not reintroduce those
owners or disabled stubs.

After restoration, search for any remaining `cfg!(feature = "replication")`
conjunction around `crate::replay::replaying()`. Review any match explicitly;
there should be none among the neutral sites listed here. This checklist was
derived from `replication-static-closure.patch` and live source reads, not from
an executed build.
