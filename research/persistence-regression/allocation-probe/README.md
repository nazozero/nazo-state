# Complete-call allocation requests

This is a separate diagnostic executable. It depends on the already generated
baseline, prior and candidate packages from `../bench/generated`, with their
ordinary `RandomState` hashing. It does not modify those packages or the frozen
performance benchmark. No `fixed-hash` or internal timing diagnostic feature is
enabled here.

The executable is available only with the `allocation-counts` feature. Its global
allocator delegates every request to `std::alloc::System`. Const-initialized,
destructor-free thread-local `Cell` counters record requests only while a measured
scope is enabled. The counters use no shared atomics, global locks or heap storage.
The count scope is the initiating thread; it does not claim to observe allocations
on other threads. The exercised Nazo synchronous paths have no probe-added worker
or persistence thread.

## Exact scope

For each selected engine and 64 B or 4096 B payload:

1. Open a new owned child under the explicit filesystem parent, using 256 shards.
2. Prefill 128 distinct `[u8; 16]` keys with `Vec<u8>` values while counters are off.
3. Replace each prefilled key once, for exactly 128 measured public `insert` calls.
   Each scope includes the caller's `to_vec`, the entire durable insertion,
   serialization/framing, unchanged synchronous submission/publication, and
   destruction of the returned old value before the scope ends.
4. Verify every resulting byte and the exact cardinality with counting disabled.
5. Execute one measured public two-key transaction on existing keys. Both callback
   `to_vec` allocations and the transaction's retirement destruction are included.
   The actual pair's shard IDs are recorded because the default hash seed varies.
6. Verify complete state, close/reopen, verify recovered bytes and cardinality,
   then remove only the owned child. All of this is outside counting.

Input-template preparation, per-operation count storage, aggregate calculation and
JSON output occur with counting disabled. The per-operation result vector is
allocated before the measured calls. A scope guard disables counting during panic
unwinding as well as the ordinary successful return.

Output retains exact per-operation counters, their totals, and whether all 128
operations have identical counts. The tx2 observation is separate. `alloc_zeroed`
is included in `alloc_calls`/`alloc_requested_bytes`; `realloc` records both the old
layout and requested new size; `dealloc` records the supplied layout size. These
are requests seen at the Rust global allocator boundary, not an allocation census
inside libc or the kernel.

**Requested bytes are not RSS, physical bytes copied, live/retained memory, or
device traffic.** A `realloc` can extend in place or move; this probe does not infer
which happened. Summed request sizes can count the same logical buffer repeatedly
as it grows. Fewer requests alone do not establish a throughput or latency benefit.
The executable deliberately reports no timing result.

The supplied parent must have filesystem magic `0xef53`; tmpfs and overlay are
rejected. That magic is shared by the ext family, so the campaign's mount receipt
must additionally identify ext4. No sync is suppressed, and no alternate journal
or mock writer is installed.

## Commands

Use the already frozen generated source tree. Do not regenerate it during another
campaign. Build once under the project's shared coordination lock:

```sh
cargo build --release --features allocation-counts --manifest-path research/persistence-regression/allocation-probe/Cargo.toml
```

Example single observation after the build:

```sh
research/persistence-regression/allocation-probe/target/release/nazo-persistence-allocation-probe --engine candidate --payload 4096 --directory /workspace/scratch/f1f58d1caba0/allocation-data
```

Run each of `baseline`, `prior`, `candidate` at both `--payload 64` and
`--payload 4096`, retaining all six outputs and the executable/generated-source
identities. The caller should hold `/tmp/nazo-state-round5-timing.lock` across the
entire probe invocation to avoid disturbing other performance work. The probe
does not acquire a second lock internally.
