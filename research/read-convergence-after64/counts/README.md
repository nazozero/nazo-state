# Read-path structural counts

This tool observes the frozen production implementation without editing it.
It contains no clocks, CPU sampling or performance ranking. Run with the same
Rust 1.100.0 toolchain and lockfile provenance as the parent research work.

```sh
cargo run --release --manifest-path research/read-convergence-after64/counts/Cargo.toml -- --keys 65536 --payload 64
```

It performs three checks:

1. A wrapper around the unchanged `RandomState` verifies the array-key hash
   output exactly, then counts `Hash`, `build_hasher`, `finish` and `Eq` calls.
   On the same store it checks ordinary versus prepared equality counts for
   every query. Preparation must hash each key exactly once and do no table
   lookup; repeated prepared reads must hash zero times but perform the same
   complete equality checks. Wrapping the key changes layout and is explicitly
   unsuitable for timing.
2. A full 64-bit collision control inserts 32 logically different keys with
   one hash, verifies all current values, then checks an absent ordinary and
   prepared query. Both must reject all 32 distinct keys by complete equality.
   This is a correctness control, not a permitted default hasher.
3. The published Kevy low-bit router distributes the acceptance keys into
   unmodified `kevy-store` objects. `walk_page` reads one physical slot per
   call. The tool reconstructs the documented 16-slot linear probe, verifies
   every full payload, reports exact slot/probe/equality counts, and checks
   the conditional-start bound `max(C / S, 1)` for power-of-two table capacity
   C and shard count S. The facade locks are intentionally absent; none of
   these counts may be called official embedded throughput or CPU cost.

The source audit proves that Nazo's read performs one `HashTable::find`; public
Hash/Eq counters do not instrument `find` itself. Multiple Eq calls are
fingerprint collisions inside that single lookup, not repeated lookups.
The checked-in production tests already cover replacement, growth, TTL,
removal/reinsertion and shrink while a prepared query remains alive. This
diagnostic complements those lifecycle tests instead of replacing them.

RandomState is newly seeded in each execution. Equality-candidate counts in
the normal-hash rows can therefore vary, while the number of hash calls and
ordinary/prepared equality equivalence are exact invariants. Kevy placements
are deterministic for the fixed keys and insertion order. No private Kevy
routing change is made.
