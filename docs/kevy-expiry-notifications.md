# Kevy expiry notification maintenance

In the original v2 20 ms TTL churn test, eight-worker Kevy PSS increased by
136.55–140.61 MiB in two seconds (approximately 68–70 MiB/s). The test
called tick without consuming the derived-state expiry queue. With the
corrected adapter, six consecutive two-second windows in one store had peak
PSS 44.46–50.99 MiB, with zero operation errors. This supports the maintenance
correction, not an indefinite stability or leak claim. The v2 churn results
were excluded from the final engine comparison.

## The retained objects and call path

The published `kevy-store` package identifies commit
`e756b61f68c90f889757914eed4ebe608e1ea0dd`; the inspected files match the
v7.0.0 source pinned in [reference-engines.md](reference-engines.md).

1. Embedded [`getdel`](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/ops_p2.rs)
   locks the owning shard and calls core
   [`Store::getdel`](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-store/src/string_rmw.rs).
   Before returning/removing a live value, the core calls `live_entry`.
2. [`live_entry` / `drop_expired`](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-store/src/accounting.rs)
   detect an expired record, call `note_expired(key)`, remove the record and
   increment the expiration counter. The independently running
   [active-expiry sampler](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-store/src/expire.rs)
   also calls `note_expired` for each victim.
3. [`note_expired`](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-store/src/notify.rs)
   unconditionally executes `self.expired_keys.push(key.to_vec())`. The
   [`expired_keys` field](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-store/src/lib.rs)
   is `Vec<Vec<u8>>`, explicitly documented as always enabled for serving-layer
   derived-state maintenance. Notification subscriptions do not gate it.
4. `take_expired_keys` drains this queue with `mem::take`. Searching the entire
   published `kevy-embedded/src` finds no call to it. The public
   [`tick`](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/store_tick.rs)
   invokes `tick_expire` but leaves the event queue intact. The benchmark's
   [maintenance adapter](../benchmarks/src/kevy_reference.rs) invokes this tick.

Repeated expiry of the same key creates another owned key and vector element;
the queue is neither deduplicated nor bounded by the number of live keys.
Each 16-byte key contributes a 24-byte vector descriptor plus its key allocation
on this 64-bit target, before allocator rounding and outer-vector spare capacity.
Removing the actual value therefore does not remove these historical events.
The absence of a queue drain establishes a source-level accumulation mechanism
in the exercised path. Its exact share of PSS still needs a separate diagnostic.

This queue is **derived-state correctness work**, not optional observability.
The field comment explicitly distinguishes `expired_keys` from `notify_events`:
secondary indexes and WATCH invalidation must follow expiration even with no
notification subscriber. In the full server,
[`drain_expired_keys`](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-rt/src/exec_notify.rs)
passes each drained key to
[`note_key_mutated`](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-rt/src/exec_mutated.rs),
which calls `store.bump_if_watched(key)` and `commands.on_write(...)` to update
those dependents. That helper does not append an AOF frame. The adjacent
`log_effect` helper is a separate AOF/replication path. This source distinction
is why discarding the queue is permissible only for the narrower benchmark
contract below; it is not safe advice for an arbitrary embedding application.

Other inspected paths do not establish the same event-history growth. TTLs live
in record deadlines and a scalar `expires` count, not an append-only deadline
heap. [`set_with_ttl`](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-embedded/src/ops_bonus.rs)
and `commit_deadline` do allocate temporary values/command arguments even in
memory mode, but those locals are dropped. The
[map probe](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-map/src/map_keyed.rs)
reuses tombstones, and removal can restore EMPTY when probe reachability allows.
Neither observation proves those paths contribute zero retained allocator or
table capacity; the short-run data contain no heap breakdown.

## Correction

The state-only benchmark calls the public `tick()` and then consumes the
expired-key queue via `for_each_shard` and `take_expired_keys`, with all
locking and destruction counted in measured maintenance. No index, WATCH
or notification consumer is configured; applications that use those
features must process their events. The benchmark workspace tests verify
the queue drain across all shards. See [the results](results.md) for the
maintained v3 comparison. Raw diagnostic samples are generated on reruns,
not committed.
