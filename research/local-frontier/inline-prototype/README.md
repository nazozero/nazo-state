# Inline native records with scoped reader announcements

Small follow-up control for issue #33, Rust **1.100.0**, Edition **2024**.
It keeps the production Baseline's `HashTable<Record<K,V>>`, inline native V,
cached hash, shard routing, TTL bookkeeping and staged transaction behavior.
Only shard admission changes to the previously reviewed Scoped protocol:
one exclusive participant announces a read in its own slot; a writer closes
the local gate and drains those readers. This is a known distributed
reader-writer locking technique, not a new hash table or a novelty claim.

There is no projection, native Node wrapper, per-value Box, reclamation history,
shared descriptor, Mode branch, reference count or garbage collector. The
payload type can still allocate its own storage; table capacity growth and
ordinary transaction temporary vectors remain charged exactly as real work.

```rust
use local_frontier_inline::{Change, Store};
use std::collections::hash_map::RandomState;

let store = Store::with_hasher_and_shards(64, 16, 4, RandomState::new());
let mut client = store.participant(0);
client.insert("count".to_owned(), 0_u64);
client.update("count".to_owned(), |entry| {
    (Change::set(*entry.unwrap().value + 1), ())
});
assert_eq!(client.read("count", |v| v.copied()), Some(1));
```

The constructor omits the earlier prototype's Mode argument; its other tested
Store/Client methods have the same shape. `Change`, `EntryRef`, `DuplicateKey`
and `SweepStats` are the actual public Baseline types. Participant indexes are
claimed exclusively, operations take `&mut Client`, and the Client is not Sync.
Registration and the `64 * (shards + 1) * participants` bytes of padded indicator
storage are explicit costs. Every writer scans that shard's fixed participants.

Reads retain their announcement throughout the callback, including a paused
callback. Therefore a paused reader blocks writers to its entire shard; only
unrelated shards remain available. This intentionally retains the Baseline's
scoped borrowing behavior. It does not inherit the Projected prototype's
same-shard progress for unrelated native identities. Inline addresses may change
after the callback, including on growth. Values never need Clone.

Updates invoke their callback once and return old native values synchronously.
Transactions acquire all declared shard gates in sorted order, take one TTL
instant after admission, and finish all changes before reopening any gate.
Callback panic publishes no staged change. Hash/Eq and destructors must not panic
or reenter; allocator failure is not an additional rollback guarantee. Removed
values are returned or destroyed after reopening, so expensive Drop does not
extend shard exclusion. Deadline checks happen after admission, and sweep retains
the Baseline's read-check/write-recheck path and conservative expiry bound.

The only unsafe accesses are the read/write permit dereferences of the table.
Their admission argument is the Scoped special case of
[the existing permission proof](../theory/PROJECTED_PERMISSIONS.md). The SC
announcement/confirmation and successful SC writer close remain essential;
TTAS's Relaxed polling does not grant access. Neither fairness nor lock-freedom
is claimed. This is an in-memory control, with no escaping guard, atomic global
snapshot or synchronous-persistence API.

Validation commands (using the exact toolchain and available dependency cache):

```text
cargo fmt --check
cargo test --offline
cargo clippy --offline --all-targets -- -D warnings
cargo test --offline --release
```

The ten contract tests cover non-Clone native ownership and exact destruction,
full-hash collisions and growth, 8,000 differential churn operations, conflicting
writers with once-only callbacks, cross-shard transactions, panic cleanup,
TTL/renewal/sweep, paused readers, protected-time expiration, destructor placement
and exclusive participant reuse. A compile-fail doctest rejects escaping a native
borrow. Any timings must bind the actual source and binary and compare the
unchanged Baseline and frozen same-layout Scoped control in the same workload.

