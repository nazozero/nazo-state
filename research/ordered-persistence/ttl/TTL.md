# Expiry redo and post-image bounds

Reproduce the recovery model with `python ttl_replay.py --old-server /absolute/path/to/nazo-state-server`. The stock reader in the retained run is main 784d6335, Linux x86-64, SHA-256 `df30d037621a9c582b3d0e16f387aa38012bc0df5d90e21c23ea8ed6e9a6677e`. The same compatibility experiment previously passed or failed identically with 94b31c84. The temporary files contain genuine length/complement/CRC Postcard frames with a 20-byte header. The unadopted extension uses enum tag 2 for an expiry update. Only the four old-reader checks execute the compiled service. The alternative recovery algorithms are independent CPython models reading checksummed files in tmpfs. CPU and elapsed time cover recovery and a value check in each fresh process. No benchmark modifies a production journal.

| Sample | Physical WAL | Keys recovered | Recovery trade-off |
|---|---:|---:|---|
| 2,048 expired 16 KiB images, then 128 PERSIST full replacements | 35,731,336 B | 128 | Existing reader opens and verifies every key |
| Same records with metadata-only PERSIST | 33,633,800 B | 0 with ordinary expiry filtering | Stock reader rejects tag 2; a reader supporting tag 2 but discarding expired images loses all 128 |
| Retain expired bodies until replay ends | 33,633,800 B | 128 | One pass, median 32,640 KiB additional peak RSS |
| Revisit unresolved final live keys | 33,633,800 B | 128 | Two full scans and 128 positional payload reads, 1,536 KiB additional peak RSS |
| 2,048 permanent 16 KiB values then expire each, current/full | 67,248,136 B | 2,048 | Ordinary reader verifies all keys |
| Same updates, deadline-only records | 33,687,560 B | 2,048 | One pass, no auxiliary payload history. Stock reader rejects tag 2 |

The second-pass model tracks final live keys for which the prior value was discarded, then finds their most recent payload. Measured CPU medians were 42.5 ms for the first full-image run, 50.9 ms with retained expired payloads, and 59.7 ms with the second pass. There is also a repeated full-image control in the raw output. These small timings vary with the host, the file sizes and verified values do not. Peak RSS growth is measured within each Python worker and includes the reopened live data. The partial two-pass prototype covers the supplied Put and expiry records. It is not a production Delete, checkpoint, or extent decoder.

For a single-pass reader that eagerly discards expired rows, deadline-only redo is sufficient whenever a live final row implies a live predecessor at every possible restart wall time. A permanent predecessor or a new finite deadline no later than its predecessor meets this condition. Finite to permanent and finite to later require a full image or another way to locate the body. Compare serialized wall timestamps when deriving this property. Runtime relative deadlines alone do not establish timestamp ordering on an instance without a fixed clock. The independent enumeration checks 32,768 five-command histories, including deletes, writes of two payloads, and four deadline choices, at six restart times. Full and guarded recovery agree on 196,608 observations.

Within-group backward references can save at most 15 duplicate bodies in a 16-command all-hot group. The fixture's 16 full 16-KiB records versus one full and 15 metadata records differ by 245,805 B. The comparison uses a restart while the first image is live. A general extension needs a recovery rule preserving the referenced body through that group, including torn tails. A batch of 16 separate preloaded keys does not contain 15 previous bodies to reference. Keeping every expiry change in its ordinary frame with its complete post-image preserves existing readers and truncation semantics. No new tag is adopted.

Historical evidence includes the bidirectional Write/Sync-with-and-without-checkpoint panel in research/type-aware-costs/receipts/cross-version.json at 94b31c84. Existing documented readers decode Put/Delete. This evidence supports format continuity for the default routes; a deliberately versioned format would need explicit identification and rollback/export handling.

## Single-Put allocation experiment

The separate Rust encoder experiment used Postcard 1.2.0 and Serde 1.0.229. A 9-byte key and a 16 KiB live value with a five-byte nanosecond stamp encoded into exactly 16,410 B in both arms. Starting with an empty vector produced a capacity of 32,798 B. Reserving Postcard's serialized size produced a capacity of 16,410 B. For the 512 KiB value the corresponding capacities were 1,048,606 and 524,314 B. These are live frame buffer capacities, independent of allocator RSS, page reclaim or subsequent writes. The frame header and CRC are unchanged. Counting the layout invokes the byte-slice serializer's constant-time length accounting and needs no custom timestamp encoding.

The server experiment isolates exact sizing from the read-and-change expiry implementation. The two binaries are built from the same strict staging and metadata-edit sources based on main 784d6335. Both validate and borrow the old value. On both builds the expiry-only setter and the ordered encoder serialize the same operation slice. In the automatic arm the buffer starts with the journal prefix; the exact arm additionally calls Postcard's serialized_size and try_reserve_exact for single Put. The executable digests are c7f045d99abb4b3b7faa8341e23cd42c4fe5e88bf79c093019f3beb1d2eca5fa (automatic) and 644bfa45663dc147835afd2d4967045d03ab28960f4e55673f06d91bf5b21ebe (exact). A preliminary build that reused a target directory produced identical executables. The driver rejected that attempt before recording a measurement. The retained two executables were built in independent targets.

To reconstruct the factor on this final tree, apply `compare-default.patch` to two disposable candidate worktrees. Apply `compare-automatic.patch` in the automatic arm only, then build each with a separate release target and verify distinct executable digests. These patches select the experimental encoder on the strict path.

Run `python expiry_tcp.py AUTO EXACT EVIDENCE_VOLUME output.csv` for the four alternating short rounds, and add `--confirm` for six longer rounds. P1 routes to default Write, P16 to write-group. The independent closed-loop TCP client uses a single connection. Replies for GETEX must match the full value. PEXPIREAT must return one. All 76 paired after-barrier WALs are byte-identical. Nonce-free absolute timestamps fix the four- or five-byte nanosecond encoding. This workload repeatedly applies the same expiry to a present key, and both implementations retain the full WAL post-image each time. Durability I/O runs on ext4.

| Five-byte, 16 KiB, longer panel | Throughput exact/auto | Server CPU time/op exact/auto | Batch P99 exact/auto |
|---|---:|---:|---:|
| P1, PEXPIREAT | 1.760 | 0.627 | 0.601 |
| P1, GETEX | 0.572 | 1.712 | 1.570 |
| P16, PEXPIREAT | 1.247 | 0.733 | 1.087 |
| P16, GETEX | 0.976 | 0.916 | 1.257 |

At 512 KiB/five-byte P1, the four shorter rounds yielded P99 ratios 3.347 for PEXPIREAT and 1.703 for GETEX; the six longer rounds gave 0.570 and 0.837. Individual rounds vary materially with scheduling. The server factor demonstrates the reduction in bytes retained across ordered frames and shows mixed timing effects. Default expiry and ordinary field-update encoders keep their previous allocation behavior. An explicitly grouped request uses exact allocation for single-Put frames. The historical full pre-reservation regression and the fixed five-byte expiry rerun are in research/state-change-costs/README.md.

## Staging only a deadline

A candidate borrowed the original row to encode the existing V1 Put, then edited its deadline in place under the same shard guards. It preserved value allocations across both EXPIRE and PERSIST. At 16 KiB and 512 KiB, a native group of 16 keys changed from 32 allocations at least as large as a value to 16, including a drop from 16 exactly value-sized allocations to zero. All 16 original row pointers survived in the candidate and zero survived in the baseline. Both arms passed full-value checks after reopen, including an already-due expiry, overwrite, delete and a deadline crossing while closed.

| Workload | Rounds | Throughput | Server CPU/op | Batch P99 | Peak RSS |
|---|---:|---:|---:|---:|---:|
| TCP Write, renew | 6 | 0.751 | 1.326 | 1.051 | 0.932 |
| TCP Write, renew then PERSIST | 6 | 0.670 | 1.440 | 2.051 | 0.937 |
| TCP Sync, renew | 6 | 0.823 | 1.167 | 0.994 | 0.782 |
| TCP Sync, renew then PERSIST | 6 | 0.961 | 1.065 | 1.706 | 0.782 |
| Embedded Write, 16 KiB | 8 | 0.658 | 1.661 | 1.417 | 0.830 |
| Embedded Write, 512 KiB | 8 | 0.740 | 1.310 | 0.729 | 0.665 |

Each cell gives the median paired candidate/baseline ratio. Both builds used Rust 1.100 release on ext4. TCP used four clients, four workers and 64 fixed 16 KiB values. Each window applied 4,096 effective updates in P16. Renew changed PEXPIREAT on every pass. The second workload alternated renew and PERSIST. Every compared WAL grew by exactly 67,280,576 B for renew and 67,262,208 B for the alternation. The CPU figures measure server schedstat time. VmHWM includes startup and seeding. Embedded trials used one caller, P16, and 2,048 or 128 updates per process at the two sizes.

Fresh-key trials gave mixed results. Sync EXPIRE and PERSIST throughput ratios were 1.838 and 1.383, while Sync GETEX was 0.703 and Write PERSIST was 0.721. A separate six-round embedded tmpfs diagnosis put the 16 KiB median minor-fault counts at 700 baseline and 4,679.5 candidate, and the 512 KiB counts at 7,941.5 and 19,077.5. Setting both `MALLOC_TRIM_THRESHOLD_=-1` and `MALLOC_MMAP_THRESHOLD_=2097152` for both processes reversed the CPU trend. Those two simultaneous changes establish an allocator/page-lifecycle interaction without isolating a single cause. The CPU and tail regressions on the default allocator ruled out adopting the candidate.

To reproduce, use two disposable copies of this revision and independent Cargo targets. The original baseline was the implementation at public commit `c6e46d20143b79863aa99b72b35c9cb62d4fafbf` with the already-due deletion fix. Apply [the experimental patch](staged-metadata.patch) to the candidate. On the baseline apply only its examples with `git apply --include='examples/*' PATCH`. In each tree build `cargo build --release -p nazo-state-server` and `cargo build --release --features fixed-clock --example ttl_native --example ttl_alloc`. Run [the TCP driver](hot_ttl.py) as `taskset -c 0,1 python hot_ttl.py BASE_SERVER CANDIDATE_SERVER EXT4_DIR`. Its default server affinity is CPUs 2–5. Use an empty temporary database directory per native invocation. Run `ttl_alloc DIR BYTES` for allocation and recovery checks and `taskset -c 3 ttl_native DIR BYTES UPDATES` for native timing. Alternate arm order each round. Use tmpfs and process minor-fault counts from GNU time or getrusage to repeat the allocator comparison.
