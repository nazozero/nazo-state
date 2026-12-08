# Physical key identity and byte-costed leaf separation

The experiments use one byte dictionary per implementation. Each row owns its value. The project allocator is untouched. A reader consumes one byte from a live borrowed view. Replacing a row transfers an owned value; the change-key phase removes one owned value and reinserts it under a previously absent key. All sample clocks enclose both halves. Destruction is timed separately. The public ByteStore baseline additionally supplies synchronization and its normal expiration contract.

For a sorted leaf containing N distinct keys with a common P-byte prefix, the exact saving on key content relative to storing full keys is (N−1)P. This excludes offsets, fences, spare capacity, allocator behavior and values. In a lexicographically sorted range, the longest common prefix of the two extreme keys is common to every key. One prefix and a concatenation of residuals represent the keys losslessly. The directory uses the shortest separator between adjacent split ranges. Compare the uncompressed control with identical ordered directory, leaf fanout, value ownership and capacity policy. Both shift suffixes on insert/delete.

Admitting one key that shares Q < P bytes can cost N(P−Q) moved or newly materialized bytes. Since the incoming key lies outside the leaf's prefix range, a directory separator can isolate it. For two groups of sizes a, b with prefix lengths A, B sharing Q bytes, the extra encoded bytes to join their payloads are (a−1)(A−Q)+(b−1)(B−Q)−Q. The cut prototype compares this delta with a leaf descriptor and fence. This structural-byte estimate excludes B-tree node slack, allocator overhead and routing latency. It also governs whether to merge underfull neighbors. This bounds the illustrated single-key expansion in this case, without implying globally optimal page partitions or hard latency bounds.

The second mechanism decomposes arbitrary binary keys into a prefix and the final R bytes (or the whole key if shorter). The residual carries its length. A prefix owns its first row directly, promotes to a residual hash table when a second distinct residue arrives, and collapses back to a singleton on removal. This makes matching repeated prefixes independent of a sorted directory. R=8 and R=16 stress dependence on where key entropy actually starts. No prefixes, namespaces or key types are supplied to any store.

Reproduce on Linux with Rust 1.100.0. Standalone builds support the synthetic backends. The optional main anchor links the checkout's default-feature crate. Pinned CPU 3 on the test host is not a required CPU number.

```sh
rustc --edition=2024 -O bench.rs -o /tmp/layout
/tmp/layout
sh build-anchor.sh /path/to/nazo-state /tmp/layout-anchor
/tmp/layout-anchor
python3 run.py /tmp/layout --cpu 3 --suite screen > screen.csv
python3 run.py /tmp/layout --cpu 3 --suite million > million.csv
python3 run.py /tmp/layout --cpu 3 --suite quotient > quotient.csv
python3 run.py /tmp/layout-anchor --cpu 3 --suite anchor-million > anchor-million.csv
python3 run.py /tmp/layout-anchor --cpu 3 --suite drift > drift.csv
python3 run.py /tmp/layout-anchor --cpu 3 --suite outlier --rounds 5 > outlier.csv
python3 summarize.py screen.csv million.csv quotient.csv anchor-million.csv drift.csv outlier.csv
```

Timing is single-thread, in fresh processes with three rotating seeds/orders. Each process builds the store without retaining input, then reads incremental anonymous proportional-set size from Linux smaps_rollup before allocating the client-side lookup keys. Workloads use 8-byte high-entropy keys, equal-length 64-byte tenant and high-entropy keys, or 64-byte keys with entropy starting at one of four offsets. Values contain 24 bytes. Each operation is sampled with probability 1/32; the reported sample P99 includes the sampling clock. These are closed-loop latencies. The caller holds precomputed query keys during lookup. Build time includes generating and transferring inputs. Full release includes dropping all live rows. No global allocator hooks, global lock simulation or background reclamation are used. Process CPU includes harness/sampling cost. Key-byte counters describe logical representation and candidate-owned key buffers. Main's internal key bytes and unsampled phase quantiles use zero as unavailable; process memory is measured for every implementation.

The public anchor uses ByteStore::default, read, insert_bytes and remove. The update API returns the previous live value. Each candidate immediately relinquishes the previous owned value. This is a physical-cost comparison of the same observed answers in a single-threaded workload; the candidates have no TTL, transaction or concurrency API. The no-arguments differential test includes empty/binary keys, strict prefix chains, 4 KiB prefix mutations, variable leaf capacities, 512 KiB values and remove/reinsert against BTreeMap. Checksums across matching traces must agree.

## Results

The five ordinary campaigns contain 111 fresh processes and 666 phase measurements. Five more rotations of the outlier across five backends add 25 independent processes. The three-way ordinary summaries are medians; clock and host variability are visible in the CSVs. The same query key multiset is reordered across seeds. Checksums matched across corresponding backends. The no-arguments model check also passed with Rust overflow checks enabled. Main was 14851df222f968d3a28d2e65f2cdbf646b3de6f4; one pinned CPU selected eight default shards. All measurements used Linux x86_64 with Rust 1.100.0. The screen and million synthetic controls were compiled before adding the optional public-anchor callback and outlier variant; the checked-in harness preserves the observed operations.

| 1,048,576 tenant keys | Build Δanon PSS, KiB | Hit wall ns/op | Sample hit P99 ns | Mixed wall ns/op | Remove+insert wall ns/pair | Final drop ns/row |
|---|---:|---:|---:|---:|---:|---:|
| Full keys in ordered leaves | 168,752 | 1,764 | 3,065 | 1,985 | 3,947 | 229 |
| Factored ordered leaves | 90,136 | 1,480 | 2,624 | 1,579 | 3,700 | 218 |
| Flat standard HashMap | 182,280 | 747 | 1,663 | 625 | 873 | 165 |
| Two-level hash, 8-byte residue | 103,180 | 1,077 | 1,943 | 682 | 870 | 269 |
| Public ByteStore | 182,312 | 538 | 1,403 | 678 | 1,263 | 86 |

Against the identical ordered control, tenant factoring reduced incremental anonymous PSS by 46.6% and hit time in all three pairs (13.7–19.3%). Equal-width high-entropy keys saved 676 KiB of 167,608 KiB; hit time was worse in two of three pairs. On 8-byte keys, public ByteStore used 84,468 KiB and delivered 328 ns/hit; the factored leaf used 86,332 KiB and needed 1,542 ns/hit. The two-level hash saved 43.4% memory against main on tenant keys, but hit time and final destruction both regressed in all three pairs. Its faster median change-key phase includes one slower pair. Changing the final entropy width from a fixed 8 bytes to a mix of 8/16/24/32 raised quotient groups from 256 to 49,408 at 65,536 keys (8-byte residue). Moving the boundary to 16 yielded 33,024 groups. No single residual width tracks the data distribution generally.

With 64 live keys sharing a 128 KiB prefix, one one-byte outlier grew the ordinary factored payload from 131,584 to 4,325,890 bytes. Deleting the outlier left 4,325,889 bytes because occupancy alone did not trigger repartitioning. The byte-costed cut changed the same counters to 131,586 then 131,584. Median insertion across five rotations was 4.682 ms for ordinary factoring (3.55–13.72 ms), 1.612 µs for the cut (0.911–2.554 µs), 2.124 ms for full-key leaves and 4.858 µs for main. Anonymous PSS stayed at 272 KiB delta for the cut and grew from 272 to 4,380 KiB for ordinary factoring. These are individual outlier times. With 65,536 drifting-prefix keys, the cut used 7,476 KiB versus 7,484 for ordinary factoring, while sampled change-key P99 rose from 1,913 to 2,233 ns. The measured case justifies byte-aware separation inside a compressed dictionary. The million-key access and destruction results rule out adopting either entire prototype as a general replacement.
