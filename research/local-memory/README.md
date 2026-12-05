# Shard-local allocation and end-to-end qualification

Compared against `5fff20624a7c7ab2047d0c801ccb581bdb1bb963` with locked dependencies and Rust 1.100.0 on x86-64 Linux. The host application chooses its own allocator. The changes add no runtime dependencies, background threads or unsafe Rust.

## Engine and service

* Compact byte rows already own stable numeric handles into a shard-local vector of exact deadlines. The arena now counts live direct handles, resets its free list when drained and releases large idle buffers during maintenance. An exclusive bank scan can rebind sparse live handles into a smaller vector after fallible reservation. Keyed overflow entries preserve their keys and exact deadlines. Retained capacity above 128 elements and occupancy of at most one eighth qualify for compaction. New and old slots coexist during packing. The reservation covers at most the pre-scan live count.
* Each sweep considers at most eight shards. One shard per call gets an optional, nonblocking idle check when its summary points into the future. Across a full rotation of these checks every shard gets a turn. A sparse arena can request a regular scan. Embedded callers drive maintenance with `ByteStore::sweep`. The TCP service uses its existing maintenance loop. Contention, lack of maintenance or a refused reservation can delay reclamation. The threshold counts elements. Process RSS also includes hash tables, live values, thread stacks and pages retained by the host allocator.
* Short-key heap values preserve up to one machine word of rebound capacity when shrinking. A 128/129-byte alternation can reuse the same buffer. Large reductions retain their previous capacity rule. Borrowed reads still observe the store's bytes, and returning an owned value still transfers its buffer.
* Atomic byte MSET and DEL share a bounded workspace for sorting by shard and original position. Every guard is held before editing any row. Duplicate keys preserve submission order in their shard. The one- and two-key paths avoid the larger stack frame. Existing public iterators are consumed and dropped before publication, including an iterator that panics in Drop. Memory-mode DEL can borrow decoded RESP keys. The durable adapter obtains ownership at its existing boundary.
* A native sweep can retire records in place when Rust guarantees that neither the key nor the value needs destruction. Other native records retain their unlocked destruction path.
* Original Write copies an encoded payload of up to 108 bytes and its existing 20-byte header into a 128-byte stack frame for a single normal write. A caller can take leadership directly only when the journal is available and the pending queue is empty. Partial writes still retry through `write_all`. Sync, larger frames and checkpoints use their established write protocol. Commit acknowledgement, a durability barrier, and checkpoint directory sync retain distinct meanings.

The KiviDB source at [382af66](https://github.com/kividbio/kividb/blob/382af66f4c20c4ce9c2d6f5aa60d20aab7813b60/src/value_slab.rs) distinguishes movable values from fixed objects and identifies sparse slabs. [Kevy v7.0.0](https://docs.rs/kevy-alloc/7.0.0/kevy_alloc/heap/index.html) assigns heap ownership to execution shards and supports cross-shard frees. Nazo-State permits arbitrary embedded caller threads to acquire a shard. The lock protecting a row already protects its private deadline handle. This narrower ownership boundary permits packing without a global heap hook, cross-thread reclamation protocol or public pointer changes.

## Combined release binaries

The embedded driver uses a named byte collection and a native account collection. Its mixed operation distribution is 45% byte reads, 15% native reads, 15% byte writes, 10% native updates, 8% two-key replacement, 5% delete and recreate, and 2% native removal and reinsertion. Mixed values oscillate between 128 and 129 bytes. The fixed mix uses 128 bytes. Stable uses 80% reads and 20% fixed-length writes. Each worker runs 2,097,152 operations. The driver checks the full live state after timing. Eight paired triples use a baseline, an identical baseline repeat, and the candidate. It samples each 64th operation and measures process CPU inside the workload boundary.

The real loopback TCP client checks every command reply in a repeating GET, SET, MSET and DEL trace. Six paired triples run on fresh servers. The client and server are pinned to different CPUs. Persistent runs separately time a barrier and process startup after a SIGKILL, then check all 384 values with the other binary. Timed traffic excludes that final barrier and startup. P32 latency measures an entire burst. Ratios below divide the candidate by the geometric mean of the two controls within each round, then take the median. Throughput is better above one. Different workload mixes have different operation costs.

| Workload / callers or pipeline | Throughput | CPU per operation | P99 | P99.9 | PSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| embedded/mixed/1 | 1.341 | 0.774 | 0.822 | 0.552 | 1.009 |
| embedded/mixed/4 | 1.067 | 0.925 | 0.943 | 1.145 | 0.989 |
| embedded/mixed_fixed/1 | 1.151 | 0.870 | 0.793 | 1.028 | 1.023 |
| embedded/mixed_fixed/4 | 1.028 | 0.913 | 0.917 | 0.965 | 1.005 |
| embedded/stable/1 | 0.980 | 1.019 | 1.040 | 0.804 | 1.019 |
| embedded/stable/4 | 1.032 | 1.001 | 1.001 | 0.977 | 1.018 |
| tcp/memory/1 | 0.972 | 1.017 | 1.017 | 1.078 | 1.045 |
| tcp/memory/32 | 1.125 | 0.836 | 0.786 | 0.914 | 0.986 |
| tcp/write/1 | 1.061 | 1.020 | 0.985 | 0.940 | 1.014 |
| tcp/write/32 | 1.171 | 0.884 | 0.639 | 0.480 | 1.011 |
| tcp/sync/1 | 1.000 | 1.008 | 0.981 | 1.098 | 0.990 |
| tcp/sync/32 | 0.925 | 1.088 | 1.337 | 1.337 | 0.974 |

For four mixed embedded callers the longer independent confirmation used 4,194,304 operations per worker and 12 paired triples. The CPU ratio was 0.924 and P99.9 was 0.904. In the initial Sync P32 matrix, 2,560 commands yield only 80 burst latencies per process. P99 and P99.9 select the same maximum. An additional eight triples used 20,480 commands per process. The longer Sync P32 series gave throughput 1.022, CPU 1.015, P99 0.953, and P99.9 1.284. That process-level P99.9 still selects the maximum from 640 bursts. A separate eight-triple repeat recorded all 5,120 burst latencies per arm. The pooled candidate P99 was 31.88 ms (0.906), P99.9 was 100.79 ms (1.097), and the worst burst was 193.04 ms versus 123.30 and 128.03 ms in the controls. Per-round median maximum ratio in this repeat was 0.909. The data leave Sync's extreme tail unresolved. Filesystem sync timings depend on the storage system. The per-process observations and identical-binary repeats are included in the archive.

## Allocation and compatibility checks

On 1,048,576 compact keys across 128 shards, clearing all future TTLs, retaining one ten-year TTL, and expiring everything together left 0, 16 and 0 incremental requested metadata bytes after maintenance. The baseline retained about 24–25 MB in each case. In a second public API test, 2,105,342 TTLs on one shard crossed the 2,097,150 direct-handle limit and exercised 8,192 actual keyed overflow records. Keeping two directly encoded and two keyed deadlines, then sweeping with concurrent readers, returned 34,094,940 requested bytes and preserved every checked value and exact deadline.

A separate system-call trace of 256 small Original Write transactions counted 513 baseline writes and 257 candidate writes including the file header. Both wrote 22,792 bytes and performed two data syncs. The final WAL-only candidate improved embedded 64-byte Write throughput by 36% for one writer and 56% for two. Its independent 4 KiB ABBA/BAAB study measured CPU 1.030 and P99 0.906. An earlier six-pair study measured 4 KiB P99 1.220. The workload does not establish a general large-frame latency improvement.

On a real Memory TCP process with 262,144 keys, cancelling far-future TTLs down to one survivor reduced PSS by 5,576, 6,268 and 5,435 KiB after 800 ms in three runs. The corresponding baseline changes were within 3 KiB. The TTL-only TCP trace also measured a cost. P1 throughput was 0.934, CPU 1.051 and P99 1.230. P32 gave 0.961, 1.032 and 1.138. The combined GET/SET/MSET/DEL trace above has a different mix and cannot stand in for an expiry-heavy deployment. The host decides when freed memory leaves RSS.

A 64-slot bitmap-page prototype released memory promptly yet reduced mixed TTL throughput by 12.1%. Immediate free at zero occupancy increased a single-shard fill/drain P99.9 by 2.919 times in its screening run. The continuous WAL encoder improved small native writes but increased 4 KiB single-request TCP cost in one version, and increased native 4 KiB CPU in another. The evidence archive retains these implementations and observations. Repeatedly forcing a high-water TTL bank down to one survivor immediately before maintenance has an explicit cost: the next refill must allocate again. For 8,192 keys, 1,024 repeated fill-to-one cycles and eight matched pairs, whole-cycle CPU was 1.081 and the maintenance section P99 was 1.386. At 65,536 keys, a 2.91-fold single-run maintenance P99 increase was followed by an eight-pair estimate of 0.993, with cycle CPU 1.026. A 250-ms cooldown reduced cycle CPU in the smaller workload but kept the old 128 KiB or 1 MiB allocation during repeated sparsity. The selected policy prioritizes reclamation when the caller runs maintenance.

## Recovery and reproducibility

Run the paired lifecycle check from a candidate checkout with Rust 1.100.0 on Linux. It creates disposable Cargo consumers and databases outside both source checkouts.

```sh
python3 research/local-memory/check_recovery.py \
  --baseline /path/to/baseline-checkout --candidate "$PWD" \
  --build-dir /tmp/nazo-recovery-build --output /tmp/nazo-recovery.jsonl
```

The default schedule runs 42 writers across original and parallel Write and Sync, sharded asynchronous WAL with checkpoints, snapshot-only and disabled persistence. It kills a writer only after the full model and the mode-specific barrier or flush have been checked. The opposite version reopens the store. Typed modes also open through the streaming bytes reader. The async mode restores a separate archive. Disabled mode must reopen empty. Tests independently inject faults and kill processes before acknowledgement, within a header, within a payload, before and after sync, and at checkpoint publication boundaries. The process-kill scenarios measure OS page-cache behavior; the study did not power-cycle the storage device.

Local debug and release all-feature workspace tests each passed 219 cases, with nine ignored entries including subprocess/fault workers. The separate AddressSanitizer gate passed 85 selected tests with leak scanning disabled. Requested-byte lifetime tests supplied independent allocation accounting. The integrated repository gate exercises feature matrices, release tests, Clippy, formatting, admission faults, Write and Sync recovery, bounded durable batches, and directory fsync retry. Supplementary tests include AddressSanitizer, 64-bit AArch64 Linux and x86-64 macOS library cross-checks, binary/duplicate-key TCP races, TTL reopen in both directions, and live resource counts. A 180-second run kept three services open, checked 367,150 replies across 191 cycles and periodically checkpointed the persistent services. The data cover one Linux host and a bounded synthetic working set.

In a separate 101-epoch create/fill/drain/drop test, all 100 post-warm single-thread epochs returned requested bytes to their starting value. The four-thread run recorded one +1,056-byte epoch. In controlled reproductions both executable versions and a standalone parking_lot lock retained 1,024 + 32 bytes on the first observed contention. Both pointers resolve to parking_lot_core's process-wide waiting table in the controlled runs. No historical pointers are available for the original outlier. Repeating fixed contention levels produced no further net growth. The WAL-only open/write/barrier/reopen/drop test returned tracked requested bytes to the warm starting value in all 127 post-warm cycles.

After strengthening the final tests, rebuilding the integrated benchmark application and server changed the ELF build IDs. All other loadable sections matched the measured executables, including instructions, constants and writable data. The exact comparisons are in the receipts.

[evidence.tar.gz](evidence.tar.gz) includes harnesses, raw samples, receipts, binary hashes, candidate patches, adverse observations and reproduction instructions.
