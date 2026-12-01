# Four-key updates on the pinned implementations

## Compared contract

U uses four little-endian 8-byte keys, already resident, with values in a bounded nonnegative range and no expiry. Nazo calls a generic, exactly-once update callback that returns the new value. Kevy calls its public INCR. Their successful numeric observations coincide for this fixture. Nazo's Change::set specifies no deadline; Kevy's INCR preserves a prior TTL, creates a missing counter, and rejects invalid types and overflow. Arbitrary application callbacks can panic or hold native references, and their side effects preclude transparent retry. The fixed increment fixture cannot establish equivalence outside its domain. [Harness and configuration](https://github.com/nazozero/nazo-state/blob/b780a0495f8b3f1afc230bdcc38a8dda43ebc701/research/51-cache-tail/contention/main.rs#L7-L49) · [U controls](https://github.com/nazozero/nazo-state/blob/b780a0495f8b3f1afc230bdcc38a8dda43ebc701/research/51-cache-tail/contention/README.md)

## Native execution

| Implementation | Work on the measured path |
|---|---|
| Nazo af3f425 | One store-keyed hash routes and looks up the key. A write guard covers lookup, visibility, callback and publication. A live hit replaces the value in its existing bucket and specifies the new deadline. With no deadline, note_expiry skips the shard atomic entirely. The guard drops before retired key/value destruction. For the harness `i64` there is no user destructor or value allocation. Each shard has at least 128-byte alignment. This separates adjacent shard headers on a machine with 64-byte lines, without specifying placement of separately allocated records. [Shard layout and expiry](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L109-L123) · [Update and publication](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L369-L426) |
| Kevy Embedded 7.0.0, e756b61f | Public write entry reads the shutdown gate, borrows the routed shard's Arc and takes its std RwLock write guard. The core looks up a live mutable entry and does checked addition directly in Value::Int, with no integer reweigh. It preserves TTL, and promotes a numeric byte string when needed. The façade passes a formatted delta to commit_write under the guard. This build enables core and persist; in-memory config has no active AOF. Conditional hooks and eviction checks occur as configured. [Write gate](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store.rs#L20-L37) · [Shard guard](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store.rs#L403-L410) · [Public INCR](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs#L138-L150) · [In-place update](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/string.rs#L305-L355) · [Commit hooks](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_glue.rs#L75-L112) |

Kevy's 256-shard route uses the byte-slice KevyHash and a mask of 255. An independent call to the official 7.0.0 crate gave shard IDs **150, 147, 246, 61** for U keys 0, 1, 2, 3 respectively. Contention between distinct keys sharing a Kevy shard is excluded for this fixture. The historical per-instance random routes for Nazo cannot be reconstructed from U's emitted rows. Holding the Nazo table fixed within each process holds its routes fixed across schedules. [Kevy route](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/shard.rs#L36-L45) · [Kevy byte hash](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-hash/src/lib.rs#L401-L418)

## Writer protocols and linked machine code

Nazo uses parking_lot 0.13.0. Its writer fast path is acquire compare-exchange on one state word and release fetch-sub on unlock. In contention the implementation can spin, park through parking_lot_core's address-indexed wait queues, and retry. Ordinary unlock with parked threads releases ownership then returns TOKEN_NORMAL to the waking thread. The separately exposed fair unlock has a different handoff path. Kevy's Rust 1.100.0 std RwLock selects the futex implementation on Linux. Its fast writer also uses acquire compare-exchange and release fetch-sub. The contended writer spins, can mark waiting writers, and may wait on a writer-notification futex. Wakeup paths consult waiter state. These are distinct implementations with common fast-path atomic orderings. Presence of these paths establishes neither the number of blocked calls nor the cache-line traffic. [parking_lot fast path](https://github.com/Amanieu/parking_lot/blob/1a5c3dd5c328b574234082e3ae4d8de078090d87/src/raw_rwlock.rs#L69-L98) · [Ordinary wake](https://github.com/Amanieu/parking_lot/blob/1a5c3dd5c328b574234082e3ae4d8de078090d87/src/raw_rwlock.rs#L505-L559) · [Spin and park](https://github.com/Amanieu/parking_lot/blob/1a5c3dd5c328b574234082e3ae4d8de078090d87/src/raw_rwlock.rs#L980-L1044) · [Rust Linux selection](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/library/std/src/sys/sync/rwlock/mod.rs#L1-L21) · [Rust writer and wait](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/library/std/src/sys/sync/rwlock/futex.rs#L172-L265)

The archived U ELF digest was reproduced by hashing the original x86-64 GNU/Linux binary, `1e1eb1b9e9cef24dd4d7b29c0fa743994617207e277751970fdda27997ad1c23`. It contains parking_lot's exclusive slow path and std futex write_contended. Kevy's facade (0x98a30) calls shard_for, takes the lock, calls the core via relocation 0x195030 → 0xf7d30, then at 0x98b09 calls i64::spec_to_string. For positive delta 1 the formatter calls malloc(19) at 0xa8523. The facade calls commit_write at 0x98b53, frees the string at 0x98b7f and releases the lock at 0x98baa. The imported allocator symbols resolve against glibc in this environment. That temporary belongs to the public façade even when the stored integer itself mutates in place. Its duration was not measured independently. This work exists even in the observed faster shared-Kevy run. [Archived ELF identity](https://github.com/nazozero/nazo-state/blob/b780a0495f8b3f1afc230bdcc38a8dda43ebc701/research/51-cache-tail/contention/source-elf.sha256) · [Build script](https://github.com/nazozero/nazo-state/blob/b780a0495f8b3f1afc230bdcc38a8dda43ebc701/research/51-cache-tail/contention/build.sh)

For the original ELF, the following checks need only GNU binutils. Other builds should locate symbols afresh.

```sh
sha256sum "$ELF"
nm -nC "$ELF" | grep -E 'incr_by|write_contended|lock_exclusive_slow|spec_to_string'
objdump -dC --start-address=0x98a30 --stop-address=0x98c70 "$ELF"
objdump -dC --start-address=0xa8500 --stop-address=0xa8550 "$ELF"
readelf -rW "$ELF" | grep -E '000000000019(5030|5210|4ed8)'
```

For the four route IDs, use a Rust 1.100.0 / Edition 2024 binary with exactly `kevy-hash = "=7.0.0"`.

```rust
use kevy_hash::KevyHash;
fn main() {
    for k in 0..4u64 {
        let hash = k.to_le_bytes().as_slice().kevy_hash();
        println!("{k} {hash:016x} {}", hash & 255);
    }
}
```

## Redis and Valkey standalone

| Implementation | Command path |
|---|---|
| Redis 8.12.0, 215f2e33 | Standard standalone command executor invokes the command proc. INCR obtains a DB-entry link, checks type and overflow, mutates a uniquely held integer object in place when the value fits, else replaces/adds using the link. It updates key-size statistics, replies and performs modification/notification bookkeeping. [Dispatch](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/server.c#L4321) · [INCR](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/t_string.c#L914-L955) |
| Valkey 9.2.1, d1a55172 | Standard standalone command executor invokes the command proc. INCR looks up for write, checks type and overflow, changes the uniquely held integer object in place when it fits, else replaces/adds an object, marks changes, increments dirty and emits a numeric reply. [Dispatch](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/server.c#L4258) · [INCR](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/t_string.c#L752-L787) |

For these two ordinary standalone INCR paths the command executor owns the mutable state during execution. Concurrent clients can queue, parse and produce replies through other parts of the server. An embedded adaptation with a dedicated owner would require passing requests/results across threads and accounting for queuing, caller lifetimes, independent-key throughput and multi-key atomic scopes. No server performance number follows from this source comparison.
