# Direct native physical-table control

This is the #42 direct-storage strong control, derived from the C5 contract at
`1913b57fa0e561acf9b83e95c1f75e26e9434886`. The new crate is `integrated-direct`.
It changes the ownership representation; it does not claim an original global
hashing algorithm or a measured performance victory.

## One representation for location and ownership

Each aligned physical cell contains four 64-bit observation words and four
`Option<Record<K,V>>` native slots. The low 48 bits of a word remain the hash
fingerprint; high fragments retain the C5 continuation/inline-gate encoding.
The stored Record contains its complete hash, exact key, native value and
optional authoritative `Instant`. There is no per-record `Box`, arena, ID
array, free chain, or extra native-owner lookup. Collision resolution and
exact overflow multiplicities remain the conventional four-slot linear-probe
control. Arbitrary `Eq+Hash` keys and non-Clone / !Unpin values are admitted.

The cell does not fit in one cache line. On the inspected x86_64 Rust 1.100.0
layout, `Cell<u64,u64>` is 192 bytes and `Cell<u64,[u8;4096]>` is 16,576 bytes.
These are actual `size_of` observations from the layout test, not allocator
allocation sizes or RSS estimates. Native values may move between guarded
callbacks, as permitted by the Baseline contract; permanent outer addresses
and pinning are not promised. Large inline bytes move during growth and
same-cell deletion tail-fill. Empty capacity is retained until store drop.

H1/H2 use the packed gate; H3/H4 use a side gate vector. H1/H3 repair an
invalidated minimum eagerly; H2/H4 retain a conservative lower bound until
an observing sweep. This matches the parent policies, including conservative
stale empty gates in the lazy controls.

## Relocation evidence is paid at its real destination

`place(record)` obtains the complete incoming deadline, discovers its actual
destination cell, and folds the deadline into that cell's gate under the
map's current anchor. Growth starts fresh destination gates at infinity,
keeps the anchor, and executes this same path once for every moved Record.
There is no second expiry traversal and no unobserved native-container
relocation. The time encoding and gate write remain actual paid operations.

Deletion tail-fill moves a survivor inside its existing physical group, so
it needs no incoming group observation. Departure can only increase the
true group minimum. The eager policies refresh when they remove the old
minimum; the lazy policies may retain a stale lower bound. Empty cells and
all native capacity remain allocated. The source old table is iterated by
reference during growth to avoid staging a whole wide Cell in the iterator;
actual compiler output is still required before any timing conclusion.

The private counterexample test deliberately omits one incoming gate update
and demonstrates a due native record being skipped. This is a malformed-state
witness, not an optional production mode.

## Complete public contract

`Store<K,V,S,H>` provides the same construction, insert, insert_until, update,
renew, remove, declared-key transaction, sweep and resident_len APIs as C5.
`read` and `read_direct` both compute the fresh hash and acquire the guard
before direct exact lookup; no temporary prepared handle is built.
`prepare_read` creates a current-key hint with an `Option<NonZeroUsize>`
physical coordinate. Every read revalidates its current full hash/key and
falls back after movement, removal or reuse. Negative results are not cached.
The coordinate carries no borrow, generation, old-incarnation or durable
origin right. For sized query keys the four-field handle is 32 bytes on the
inspected eight-byte-pointer target.

The numeric coordinate is `4*cell+slot+1`. Every constructed Cell owns four
actual nonzero-size Record slots, so the Vec byte bound proves that this
expression fits within `isize::MAX` and is nonzero. Decode subtracts one,
then divides/modulos by four. Revalidation uses bounds-checked current-table
access. There is no public constructor accepting arbitrary raw coordinates.

The shard read/write guard is the lifetime/publication mechanism and is
credited as an inherited conventional technique. Transaction callbacks run
once with all declared shards locked in canonical order. Capacity is prepared
after the callback and before durability; old coordinates are revalidated
before each applied change because reserve or an earlier deletion may move
records. Retired native values and keys are destroyed after releasing the
shard guards. Hash/Eq/destructors retain the parent's no-panic/no-reentry
premises.

The optional durability wrapper preserves key-scoped payload origins, the
shared lifecycle replay and Baseline journal. Physical coordinates never
become origins. A successful sync precedes native publication. These are
inherited semantics and real-file tests, not physical power-loss evidence or
new durable throughput claims. The wrapper still does not add checkpoint or
group-commit APIs.

## Validation lineage and commands

The seven durable tests and five semantic tests are explicitly adapted from
the C5 independent audit. Running them here is author validation, not a new
independent review. Shared journal/lifecycle unit tests also retain their
original provenance. New direct-table tests cover native inline movement and
unique destruction across growth/expiry/removal, preservation of packed gate
fragments under tail-fill, the missing-incoming-evidence counterexample, and
large-value capacity retention. The source is safe Rust and forbids unsafe.

```sh
PATH=/home/agent/.cargo/bin:$PATH \
CARGO_HOME=/workspace/scratch/f24e11454917/toolchain/cargo \
cargo +1.100.0 test --offline --manifest-path research/issue42-paid-location/direct-native/Cargo.toml --all-features

PATH=/home/agent/.cargo/bin:$PATH \
CARGO_HOME=/workspace/scratch/f24e11454917/toolchain/cargo \
cargo +1.100.0 clippy --offline --manifest-path research/issue42-paid-location/direct-native/Cargo.toml --all-features --all-targets -- -D warnings
```

`storage_stats()` supplies a quiescent capacity observation without adding hot
path counters. It reports actual Vec capacities multiplied by Rust element
sizes for cells and auxiliary vectors. It excludes store/shard control
allocations, nested payload allocations, allocator size-class slack and RSS;
its separately locked shard sum is not an atomic concurrent snapshot. A
separate allocator census remains necessary.

No benchmark matrix is run by the implementation author. Same-build controls,
source/ELF freeze, independent source review, paid setup/growth/destruction,
retained-capacity observation, and measured latency/resource scope are the
parent research task's responsibility. The #35 formal physical-host/PMU
admission remains unresolved.
