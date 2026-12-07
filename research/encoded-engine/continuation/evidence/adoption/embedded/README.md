# Embedded production adoption comparison

The final Nazo-State runtime and Kevy Embedded 7.0.0 were built into the same optimized Rust executable. The experiment covers 144 independent process runs in 18 workloads, 54,804,480 measured operations and 2,705,920 final key checks. All checks passed. For this host and set of workloads, Nazo-State is competitive on general byte workloads and exposes material advantages in ordinary replacement and ownership transfer. Kevy has clear advantages in canonical decimal counters and the latency of unsynchronized individual writes.

## Runtime and scope

The product code matches revision `4418cf2685dcedfa5831b2ae2d3f773f25363cc7` and the subsequent evidence revision `6f0e82c701b08bf119454aeca78e665174a13a50`. The local checkout used for the driver was `8076b7631e0fd27b319f87eb3632338f2f63c691`. All three share the same product `src` tree `9f94709459a55a1f842507c29f2264541db3575d`, `crates` tree `8419b97a57905733e74b2582a9e8718503cc6f0d` and root package manifest. Nazo-State used its public byte and persistent APIs with the persistence feature. The peer used the unmodified registry release with its core and persist features. Its crate SHA-256 is `577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4`. The shared benchmark ELF SHA-256 is `edeec930d99f591f46acb6f11bb4c50e801b1296e529685db0d8695d6fcf0c7c`.

The x86-64 Linux VM reported an AMD EPYC 9V74 processor. Both engines used 64 shards, no TTLs, no network, the same Rust 1.100.0 release toolchain, thin LTO and one codegen unit. Each scalar run used CPU 5, and two-caller runs used CPUs 5 and 6. The other research workloads were assigned separate CPUs and shared the VM and storage device. The durable runs used fresh directories on the same ext4 volume. Relative measurements apply to the tested pair of engines and host.

The same key and value pool, ownership contracts, randomized key sequence, measurement code and untimed end-state oracle were used in both arms. Sixteen-byte binary keys are fixed across the pair within a round. Each of four rounds has a distinct seed. Engine order alternates by case and round. Memory cases use 524,288 operations on 32,768 keys, except the integer case uses 32 shared hot keys and the 4 KiB cases use 262,144 operations on 4,096 keys. The mixed workload performs approximately 80% owned reads and 20% blind writes. The lifecycle case measures one owned take and a subsequent independent unconditional set as one operation. Each worker's non-counter keys are disjoint. Integer workers address the same keyspace. The integer cell reports a nominal 64-byte value-pool setting, but its actual values are variable-width decimal ASCII counters initialized to zero.

Memory latency samples one operation in 32. Durable latency samples each operation, excluding the final batch barrier. CPU is process-wide and includes the measured barrier. PSS and RSS use Linux smaps_rollup with the driver and live store resident. Recovery time starts immediately before reopening the previously closed store. Full-byte verification of all rows is outside timings. Four paired seeds establish local reference ranges. Throughput swings are substantial in some two-core rows, so small gains there do not establish an ordering.

## Memory results

Throughputs are medians of the individual process results, in millions of operations per second. The ratio column is the median of the four within-seed throughput ratios. These aggregations need not be identical. Full paired ranges, CPU, p99, p99.9, memory and reopen measurements are in `summary.csv` and all individual runs are in `rounds.jsonl`.

| Workload | Callers | Nazo M/s | Kevy M/s | Median paired ratio |
|---|---:|---:|---:|---:|
| Borrow 64 B | 1 / 2 | 16.19 / 24.23 | 10.83 / 22.36 | 1.57 / 1.17 |
| Owned get 64 B | 1 / 2 | 7.49 / 19.33 | 6.07 / 16.98 | 1.46 / 1.14 |
| Blind set 64 B | 1 / 2 | 13.11 / 28.75 | 5.98 / 9.81 | 2.39 / 2.85 |
| Mixed 64 B | 1 / 2 | 7.90 / 14.86 | 6.65 / 13.18 | 1.15 / 1.20 |
| Take and reinsert 64 B | 1 / 2 | 5.80 / 9.80 | 2.74 / 5.16 | 2.14 / 1.93 |
| Atomic decimal increment | 1 / 2 | 11.42 / 12.98 | 18.42 / 22.83 | 0.62 / 0.53 |
| Owned get 4 KiB | 1 | 2.74 | 2.47 | 1.07 |
| Mixed 4 KiB | 2 | 5.44 | 3.40 | 1.71 |

The 32,768-row 64-byte tests measured about 6.7 MiB PSS for Nazo and 9.9 MiB for Kevy. Double-caller mixed 4 KiB PSS was 19.3 versus 35.8 MiB. For the double-caller 64-byte mixed case sampled p99 was 0.386 versus 0.360 µs. The individual paired throughput ratios for this case ranged from 0.49 to 1.59. The 4 KiB single-caller owned read similarly spanned 0.81 to 1.16. The decimal increment deficit held in every round. Kevy's public INCRBY retains an integer representation internally. The Nazo update parses the existing canonical decimal bytes and produces the new representation while holding the shard guard. Both return the integer and publish the canonical decimal representation atomically.

## Durable SET and recovery

The Write case performs 16,384 updates of 64 B over 1,024 keys. The Sync case performs 1,024 updates of 64 B over 128 keys. Seed writes are flushed before timing. The reported batch throughput includes one final durability barrier in Write. All results use the same set of single-key requests, then both stores are closed, reopened and verified byte-for-byte. This table measures clean reopen after confirmed storage. Crash-injection results are a separate body of evidence.

| Contract | Callers | Nazo ops/s | Kevy ops/s | Median paired ratio | Per-return p99 µs, Nazo / Kevy | Reopen ms, Nazo / Kevy |
|---|---:|---:|---:|---:|---:|---:|
| Write plus batch fence | 1 | 1,668,332 | 223,143 | 7.35 | 1.78 / 0.64 | 2.99 / 12.78 |
| Write plus batch fence | 2 | 777,108 | 242,031 | 3.29 | 19.55 / 0.93 | 3.51 / 14.40 |
| Sync on each return | 1 | 1,841 | 1,183 | 1.56 | 2,457 / 3,639 | 2.07 / 4.85 |
| Sync on each return | 2 | 3,775 | 2,423 | 1.48 | 2,189 / 2,876 | 2.63 / 5.76 |

**Individual Write returns have a different cost distribution.** With the final storage fence excluded, the same runs delivered 2.094 / 0.851 M SET/s for Nazo and 2.841 / 3.501 M SET/s for Kevy at one / two callers. Median time between all request returns and the durable batch endpoint was 1.96 / 1.78 ms for Nazo and 67.88 / 63.59 ms for Kevy. Write CPU per update including the fence was 488 / 1,418 ns for Nazo and 922 / 1,013 ns for Kevy. Single-caller Sync CPU was 45.91 µs for Nazo and 37.57 µs for Kevy. Substantial differences in these local results justify documenting ownership and confirmation boundaries.

Nazo Write completes the frame write to a File before returning and synchronizes the written prefix on the explicit barrier. Kevy's default Linux No configuration uses 4 MiB file-backed shared staging rings per shard. An acknowledged staged record is recoverable after process death while the kernel survives. Kevy's `fsync_aof` drains the stages and fsyncs each dirty shard. Both partial-batch endpoints therefore support process-restart recovery under their published contracts. Both complete stable storage at the final measured fence. There is no claim about recovery of a pre-fence write on power loss. The source locations are Nazo `src/commit.rs`, `src/journal.rs`, `src/durable.rs` and Kevy Embedded 7.0.0 `src/config.rs`, `src/shard_restore.rs`, `src/store_persist.rs`, with Kevy Persist 7.0.0 `src/aof_stage.rs`, `src/aof_queue.rs` and `src/aof.rs`.

## Independent source review

- Borrowed single-key reads retain the table guard only across the user callback. Owned reads copy under the guard. A short key with a heap value can transfer its buffer when taken. Value-capacity reuse has an explicit slack bound, and replaced allocations on the normal set path can be retired outside the write guard.
- The typed layer dispatches to the same backend. Static integer encodings use fixed-size arrays, while the default custom encoding can allocate. Offset projection and fixed-width field edits operate directly on the row. A missing or expired row is rejected before the edit, range checks precede writes, and the guard-backed saved bytes restore content on a callback or journal failure. The copied rollback field is at most 32 bytes inline, with a fallible allocation for wider fields. A journaled field update still records the full after-image. This is a real persistent-write cost.
- A two-key transaction acquires shard locks in monotonically increasing order, validates full-key equality for duplicate detection and stages both changes before publication. It locates the second row again if a first same-shard mutation could invalidate the bucket. Fixed-size encoder outputs may update an unchanged extent in place. General transactions sort their routes and share a single lazy clock sample. The public codec publication boundary seals transferable output types, so arbitrary application destructor code cannot run during partial publication.
- The sampled workloads and the source review support adopting the embedded engine under a balanced production criterion. Dedicated decimal counters, some small mixed runs and concurrent individual Write latency are explicit tradeoffs. This panel addresses ordinary Rust byte semantics. Typed-field timing, fault recovery, long-duration and TCP evidence belong to their corresponding PR experiments.

## Reproduction

Use the attached driver and lockfile with Rust 1.100.0. Set the Nazo dependency path in `driver/Cargo.toml` to a checkout with the recorded product trees. Build with `cargo build --manifest-path driver/Cargo.toml --locked --release`. The measured host dependency path is retained in the original manifest. To reproduce the original process layout on a host with CPUs 5 and 6, run `python run.py --binary /absolute/path/to/embedded-adoption --root /path/on/ext4 --out rounds.jsonl` in a fresh output directory. Pass an empty output file since the runner appends completed arms. Run `python summarize.py` beside the resulting data to regenerate `summary.csv`. Each line of raw data includes its seed, process order, CPU and wall timing, operation count, sampled tail and verified final-row count. No product source was modified for these comparisons.
