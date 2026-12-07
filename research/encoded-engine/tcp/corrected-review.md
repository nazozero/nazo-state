# Corrected candidate, TCP and durable confirmation

The release binary comes from source tree `fee2003fc663f3c221e22a3b6ad92fb07f5ec98b`. The detached verification commit was `f2f7bf66ce44b5e9225a64d51d4b21f55773260e`. The baseline is upstream `fa058c811984f910eafbca410b28c033d760a0de`. `corrected-identity.txt` records the release ELFs, candidate rlib, exact compiler and LLVM. The before/after trees were checked for changes to `src/` and `crates/`. The host was shared. Part of the TCP trial coincided with recovery from memory pressure during separate build jobs.

The same six alternating `main / candidate` and `candidate / main` pairs ran 2,048 timed 16 KiB SETs per connection across four concurrent connections, with 32 warmups per caller. Each row is a new server and a new state directory on ext4. `corrected-raw.csv` has all 36 rows and `corrected-paired.csv` has medians, ranges and directional counts. Rates below are elapsed-time throughput including the final response. The three ratio columns summarize the six individual pairs.

| Workload | Main → candidate median calls/s | Throughput ratio (range) | P99 ratio (range) | P99.9 ratio | PSS KiB, main → candidate |
|---|---:|---:|---:|---:|---:|
| Memory, changing shared value | 72,488 → 72,573 | 1.079 (0.852–1.237) | 1.020 (0.688–1.530) | 1.009 | 1,555.5 → 1,676 |
| Write, changing shared value | 32,944 → 47,268 | 1.596 (0.864–4.462) | 0.442 (0.112–1.787) | 0.309 | 1,384.5 → 1,594.5 |
| Sync, identical shared value | 2,175 → 2,322 | 1.075 (0.943–1.214) | 0.769 (0.622–1.077) | 0.752 | 1,703 → 2,003.5 |

Memory P99 was higher in three pairs and lower in three. Write and Sync P99 were higher in two pairs each. Short-window and previous longer-window regressions remain in `final-paired.csv` and `confirm-paired.csv`. Across all three workloads the corrected candidate used more PSS in every pair. A single end-of-run PSS sample measures the whole process, including proportional file-backed mappings. It cannot identify a per-entry memory penalty.

## Recovery, ACKs and embedded callers

`corrected-service-faults.json` records the unchanged server protocol probes on the corrected ELF. Memory, default Sync, explicit Sync and Write returned all 64 ordered pipelined increments and the 256 slow-peer reads. Each durable policy recovered state after SIGKILL. Injecting EIO on the Write durability barrier halted the corresponding pipelined suffix and suppressed reads through another connection.

`corrected-churn.csv` covers 16 epochs in each mode and 52,224 checked application commands, plus whole-dataset value and TTL queries after every epoch. The durable server writes a checkpoint plus 64 acknowledged suffix commands before the eight-epoch process boundary. Each durable mode recovered all 256 keys from its first and final SIGKILL. The last reopen is checked after the CSV loop. The older 256-epoch stability run remains specific to its recorded ELF.

`../persistence/corrected-raw.csv` contains 78 release-harness executions in three rotated rounds. It checks every previous value, the final same-key predecessor relation, successful reopen and unchanged SHA-256 of the 4,096 × 16 KiB legacy WAL fixture. Main generic default open versus candidate default open took median 100.0 → 43.9 ms in Write and 98.4 → 53.6 ms in Sync. For shared changing values the four-caller candidate return-old API achieved median paired throughput of 2.023× main generic in Write and 1.027× in Sync. Against main's explicit byte insertion, the same candidate reached 0.789× and 0.936×. The three pairs in each explicit comparison all favored main for throughput. The raw fixture and benchmark identities, CPU, latency tails and PSS are in the same directory.

## Execution paths for the hot key

The TCP test passes the exact six bytes `shared`. The integer fast path for exactly eight-byte keys is never entered by this test. The candidate adds a length comparison and both builds hash the six bytes through `AHash::write`. The Memory engine, RESP decoder, admission code, reactor and 50 ms maintenance interval are identical at source level. Both Memory builds perform an unconditional `ByteStore::put`, acquire the selected shard's write lock, find the matching short-key heap row, and copy the same 16 KiB into its existing allocation once it is warm. The candidate extends physical table shapes, including deadline-free long rows, and changes the bounded sweeper. This pure short-key workload does not populate the new long-row banks. Whole-program layout, allocator placement and scheduling can still change an end-to-end result.

The Write service on main allocated owned key and value, acquired its native shard lock, encoded the WAL change there, appended and moved the previously allocated value into place. The candidate preallocates and builds the equivalent raw Put frame before the shard lock. Its guarded borrowed update uses a conditional-update entry point to publish a blind set. The normal short-key heap arm locates the row, passes a live predecessor to the callback, and copies the borrowed value into resident storage after append. The permanent blind callback ignores that predecessor, allowing compiler elimination of some of the source work. Both versions reach unchanged `commit.rs` and `journal.rs`. A normal 16 KiB frame writes its header and payload, and the Write policy has no implicit fsync for that ACK. The Sync workload separately qualifies for the existing service grouping path.

## Single-change and identical-ELF controls

`corrected-causal.tar.gz` contains the two isolated patches, 48 fresh-server observations in the same 8,192-ACK protocol, all paired summaries, ELF identities, and the blind-publish variant's service-fault and churn receipts. A control build from the independent checkout produced the byte-for-byte same ELF as the corrected release. Each variant was built separately against the unmodified corrected source; the two changes never coexisted.

| Trial | Throughput ratio (range) | P99 ratio (range) | P99.9 ratio | Server CPU ratio |
|---|---:|---:|---:|---:|
| Memory, identical control ELF versus itself | 1.153 (0.956–1.399) | 0.883 (0.454–1.027) | 1.069 | 0.921 |
| Memory, remove the eight-byte hash special case | 1.154 (0.839–1.707) | 0.911 (0.615–1.219) | 0.963 | 0.866 |
| Write, identical control ELF versus itself | 0.921 (0.372–1.059) | 1.220 (0.759–4.537) | 1.091 | 1.101 |
| Write, publish the blind put directly after append | 1.048 (0.862–2.895) | 0.826 (0.146–1.297) | 0.906 | 0.964 |

Removing the unused integer route produced essentially the same median throughput ratio as rerunning identical machine code. Memory's six-byte observation provides no reliable basis for removing the eight-byte optimization. The blind-publish experiment took the same shard write lock, appended, and called `Table::upsert` instead of requesting an old entry through a callback. Its P99 fell in five of six pairs. The identical-ELF Write control varied more widely in either direction than most effects in the experiment, and the new direct publish method adds another persistent mutation entry point. The isolated patch passed all service-fault checks and 26,112 mixed application commands with both durable modes reopened. Neither probe was applied to the release.

Reproduce each probe from a clean checkout at the source tree above. Build a release control with `cargo build --release --locked -p nazo-state-server`, save the ELF, apply just the corresponding patch with `git apply`, rebuild with the same compiler and Cargo settings, and save that ELF. Run `ROUNDS=6 TCP_PUTS_PER_CALLER=2048 TCP_CASES=memory:shared:changing python run.py CONTROL VARIANT EXT4_TEMP` for the hash probe, and substitute `TCP_CASES=write:shared:changing` for blind publish. Supply `CONTROL` in both argument positions for the corresponding A/A. Each runner writes one JSON object per process. `summary.py` derives the raw and paired CSVs.
