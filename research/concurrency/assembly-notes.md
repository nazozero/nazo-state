# Source counts and target instruction check

Target: `x86_64-unknown-linux-gnu`, Rust 1.100.0, LLVM 23.1.5, release thin LTO,
one codegen unit. Binary and source digests are in the matrix manifests. This
inspection is of generated instructions, not measured PMU/cache/coherence events.

The packed SC workload has ordinary `mov` loads on its read branches, `lock
cmpxchg` reservations on the writer branch, and memory `xchg` instructions for
SC publication stores. The split candidate adds a separate atomic payload
access and its SC payload store also becomes a memory `xchg`. An SC load in
this target build does not perform a shared metadata RMW. These observations
are target/compiler-specific; they are not a proof about all Rust targets.

The first matrix's packed workload contained reservation instructions at
`0x24cc1` and `0x24d1c`, and ordinary commit publications at `0x24e05` and
`0x24e0e`. Additional `xchg` instructions belong to cleanup/rollback paths, so
counting every static occurrence would not be an operation cost.

Reproduce inspection on a built binary:

```sh
nm -C research/concurrency/kernel/target/release/measure | rg 'measure::workload'
objdump -d -C research/concurrency/kernel/target/release/measure
```

Use the symbol boundaries from that exact build. Adding even an unrelated
backend can change addresses and layout, which is why both matrices preserve
source and binary hashes rather than assuming stable instruction addresses.

The source-level atomic-access comparison remains the defensible minimal ledger: packed
successful point read 1 load, packed k-cell snapshot 2k loads, split point read
3 loads, split k-cell snapshot 3k loads. Writers reserve their full footprint;
the split writer additionally loads/stores its payload. Retries, branch work,
loop work, sampling, cache misses and scheduling are separate costs. No number
of nanoseconds per CAS or cache-line transfer is inferred from this ledger.
