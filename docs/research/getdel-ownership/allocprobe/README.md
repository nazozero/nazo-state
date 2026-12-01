# GETDEL allocation and ownership diagnostic

Tested against Nazo-State af3f425c13d345e168eddb91dec60ee53baee237 and kevy-embedded 7.0.0 in memory, with 256 shards and manual Kevy TTL reaping. All keys have 16 bytes and all stored values have no TTL. Both engines run in one optimized executable. Each cell seeds 4096 distinct keys and checks all outputs and final misses.

Run from this directory in a checkout whose production source matches af3f425, with Rust 1.100.0. Only the relative dependency path was adjusted when moving this diagnostic into the repository.

```sh
cargo +1.100.0 run --release --locked > receipt.csv
sha256sum receipt.csv
```

The global allocator wraps Rust System and increments thread-local counts only inside the selected phase. GETDEL covers removal through return. Validation is outside the measured phase. A separate phase drops the owned Vec. DEL includes conversion to the public benchmark's existence/count result. This makes the timing of deallocation inside Nazo DEL the caller's conversion, outside the store lock. Memory address comparison uses an integer captured while the public borrow is live. It never dereferences the old address. A single caller and one-time deletion per key prevent concurrent replacement.

The 64-byte range is significant for Kevy 7.0.0. Its inline capacity is 23 bytes, and ArcBulk is selected for values larger than 64. The 16-byte cell is a positive control for an owned Vec allocated from inline storage. Both source paths and address plus allocation counts identify transfer for the 64-byte cells. This diagnostic makes no latency, contention or PMU measurements.

The five independent repeat processes produced byte-identical CSV output. The source SHA and the measured ELF SHA are recorded in hashes.sha256 and measured-elf.sha256 respectively. Only text evidence is included.
