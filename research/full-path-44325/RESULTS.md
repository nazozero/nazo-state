# Full-path review of 44325f2

The branch retains three changes. A shared counter formats its stored decimal and RESP integer once. The response grows after the atomic engine update returns. The server's private Postcard decoder copies a checked byte slice into its owned value on recovery. ByteStore has an explicit, per-shard shrink operation for applications whose working set has contracted. The ordinary read and write APIs, on-disk writer and default synchronous journal keep their existing contracts.

The merge gate remains open. Several measured cells fall short of main or competitors on the same workload. The repository's own acceptance criteria require independent repetitions, qualifying tail populations and resource results for each mandatory shared cell. Averages across operations do not close those gates.

## Public entry points and horizontal comparisons

These numbers are medians across four process blocks from the same independent runner job, commit `24e8105`. Memory mode, four 512 KiB callers or sixteen shared-key callers, one outstanding request per connection. The runner allowed two CPUs to the server and two different CPUs to its client in every arm. Every cell verifies protocol replies and final state. Main and PR are independently built Rust 1.100.0 release binaries. Peer versions are Redis 8.12.0 and Kevy Server 7.0.0.

| Workload | main ops/s | PR ops/s | Redis ops/s | Kevy ops/s |
|---|---:|---:|---:|---:|
| DEL of an existing 512 KiB value | 18,697 | 19,170 | 34,827 | 22,492 |
| SET NX, 512 KiB, key absent | 7,610 | 7,374 | 7,099 | 5,010 |
| SET NX, 512 KiB, key exists | 13,535 | 14,581 | 15,026 | 12,592 |
| SET overwrite, 512 KiB | 14,072 | 14,403 | 15,081 | 10,676 |
| MSET, four 512 KiB values per command | 3,310 | 3,182 | 3,901 | 411 |
| SETEX overwrite, 512 KiB | 14,012 | 13,517 | 16,310 | 10,935 |
| INCR, one hot key | 202,590 | 195,677 | 105,201 | 154,015 |
| GETDEL, one initially present key | 194,129 | 200,615 | 106,897 | 162,505 |
| SET NX, one shared key | 198,006 | 193,704 | 105,092 | 159,866 |

Each large command has only 128 samples per round and arm. Within a profile the server remains up while a fresh client initializes and verifies each command workload. Each 8,192-request shared GETDEL run has one successful removal, followed by misses. Each shared SET NX run has one successful insertion and 8,191 rejected conditional writes. In the separate steady 512 KiB lifecycle, four connections repeatedly fill their own 32 keys with successful SET NX, verify a rotating full value, and delete all keys. Each run measured 102,400 SET NX and 102,400 DEL samples per engine. The exploratory forward run used the earlier counter-plus-decoder build (3,927 cycles/s). For the full production candidate we use the subsequent reverse run and a separate forward run, both on the integrated ELF 365e0c7f9e73. In these two fixed-candidate runs Nazo completed 3,021 and 4,390 cycles/s. Two-run medians were 3,705 cycles/s for the PR, 3,580 for main, 4,161 for Redis and 4,771 for Valkey. Median server CPU per cycle was 622, 649, 386 and 793 µs respectively. End-of-run PSS was 1.94, 1.94, 56.18 and 72.91 MiB. The full cycle includes refilling and releasing memory. Large DEL P99.9 medians were 2.89, 3.36, 6.11 and 13.32 ms, with substantial variation between runs. The individual PR DEL P99.9 values were 3.743 and 2.043 ms.

On the four-round hosted tail panel, 131,072 verified independent-key responses per process support a descriptive P99.9. The PR had 256.8 µs GET and 425.9 µs SETEX, main 200.3 and 357.7 µs, Redis 1,068.7 and 682.8 µs, and Kevy Server 215.7 and 274.6 µs. A separate hosted job for the same candidate binary gave 204.4 and 221.1 µs for the PR, 221.3 and 179.8 µs for main. The independent jobs reused the same reported Azure machine identity. A further holdout job at 924ed00 measured PR GET/SETEX P99.9 of 273.7/254.4 µs versus main 501.0/257.7 µs. At 512 KiB, its PR DEL again trailed Redis (15,221 vs 27,663/s), while MSET led (2,755 vs 2,061/s). Variation across repetitions and jobs is visible in the raw records.

A post-hoc consistency check compares identical main and production-candidate ELFs across the three hosted jobs after the explicit trim was added. It computes each ratio within a round before taking the median over 12 blocks. PR/main throughput was 1.015× on large DEL, 0.978× on successful large NX, 0.943× on MSET, 0.979× on hot INCR, and 1.008× on hot GETDEL. The MSET CPU ratio was 1.066×. The first four MSET blocks had different preceding large-command setup from the other eight. Restricting to the latter eight matched-preconditioning pairs gives 0.915× throughput and 1.066× CPU. This signal prompted a separately controlled comparison. For the qualifying 131,072-sample small-value GET and SETEX cells the paired P99.9 ratios were 1.008× and 1.012×. The direct-handler counter win therefore does not translate to a general wire-throughput win over main.

### Isolating the MSET signal

An independent hosted job rebuilt main, counter only, decoder only, explicit shrink only, all three together, and main again at the same path. Both main executables were byte-identical. Six balanced orderings tested each arm with the same preconditioning (DEL, successful and failed NX, SET), the same four-value MSET, and separate small SET/MSET controls. All 252 measured cells and final-state checks passed. Against the first main, paired large-MSET throughput/server CPU was 1.053/0.920 for counter only, 1.072/0.848 for decoder only, 0.995/0.987 for explicit shrink, 0.987/0.942 combined and 0.995/0.947 for the byte-identical main repeat. Against the second main, the combined build measured 0.995/1.036. The baseline-repeat throughput range was 0.799–1.221. Attribution to any one source change or to linker layout is unsupported. The earlier jobs reused four input seeds across three jobs. The isolation experiment used six different seeds and rebuilt executable identities. The earlier adverse production-binary comparisons remain part of the decision. Locally, a separate 252-cell same-path rebuild measured combined/main large MSET at 1.101× throughput and 0.938× CPU, while 64 B SET was 0.930× throughput and 1.055× CPU. The control with 32 full-size MSETs counted the same large allocations, copies and successful receive calls in all six arms. Five selected hot functions retained the same instruction mnemonic sequences. These observations do not establish identical operand values, memory placement or runtime costs.

### Six-process local confirmation

Six fresh servers per engine and profile, with reversed arm order in adjacent blocks, produced 396 verified command cells on the local host. Each server received four CPUs, each client a disjoint four, and each round used the same key/value bytes across engines. The numbers below are within-arm medians in commands/s. The case sizes and shared-key success counts match the hosted screen. The large-command screens still have too few observations to report extreme tails.

| Workload | main | PR | Redis | Valkey | Kevy Server | KiviDB |
|---|---:|---:|---:|---:|---:|---:|
| large DEL | 14,414 | 12,826 | 31,061 | 36,521 | 6,809 | 11,890 |
| large SET_NX | 4,351 | 4,979 | 5,119 | 3,345 | 2,360 | 2,479 |
| large SET_NX_FAIL | 8,341 | 7,335 | 5,270 | 5,492 | 4,582 | 5,713 |
| large SET | 6,482 | 6,308 | 6,428 | 5,963 | 4,199 | 4,559 |
| large MSET | 2,203 | 2,008 | 1,930 | 1,268 | 629 | 1,066 |
| large SETEX | 7,143 | 7,416 | 6,186 | 6,426 | 4,896 | 4,287 |
| hot INCR | 125,047 | 127,250 | 75,965 | 80,948 | 89,292 | 85,043 |
| hot GETDEL | 127,266 | 120,472 | 78,802 | 95,503 | 99,008 | 106,737 |
| hot SET_NX | 133,530 | 135,508 | 80,271 | 94,572 | 122,222 | 98,553 |
| tail GET | 156,694 | 147,536 | 87,503 | 132,907 | 120,402 | 132,281 |
| tail SETEX | 148,882 | 140,876 | 84,208 | 105,809 | 117,418 | 115,917 |

In the six local blocks, PR/main paired median throughput was 1.151× on successful large NX, 0.895× on failed large NX, 1.021× on hot INCR and 0.886× on hot GETDEL. The local 64 B GET/SETEX P99.9 medians were 1.533/2.145 ms on the PR and 1.425/1.564 ms on main. CPU and scheduler exposure differ from the hosted jobs. There is no uniform ranking across those conditions.

### Scheduled arrivals and the working set

The local worker-paced TCP driver schedules absolute due times and uses 16 P1 connections, 1,024 keys, 4 KiB values and 131,072 completed requests per workload. It validates final values and TTL. Six independent processes per engine, input rate and operation produced 96 checked cells. The scheduled interval includes client send lag and request/response time. The overloaded cells miss their target rates.

| Scheduled/s | Operation | PR completed/s | PR send-to-reply P99.9 | PR scheduled-to-reply P99.9 | Main scheduled P99.9 | KiviDB scheduled P99.9 | Redis scheduled P99.9 |
|---:|---|---:|---:|---:|---:|---:|---:|
| 40,000 | GET | 39,994 | 3.54 ms | 80.22 ms | 100.93 ms | 107.22 ms | 65.59 ms |
| 40,000 | SETEX | 39,998 | 3.89 ms | 52.85 ms | 65.72 ms | 67.86 ms | 56.84 ms |
| 400,000 | GET | 158,641 | 1.40 ms | 498.20 ms | 473.83 ms | 632.03 ms | 1,079.77 ms |
| 400,000 | SETEX | 154,962 | 2.20 ms | 517.21 ms | 467.93 ms | 735.05 ms | 1,005.85 ms |

The first two integrated GET runs at scheduled 400,000/s gave 5.88 ms send-to-reply and 1,331.43 ms scheduled-to-reply P99.9, versus 1.40 and 498.20 ms across all six. This spread matters when comparing high quantiles on virtualized hardware. Neither metric solely isolates the server queue.

A two-process-per-engine TCP panel filled and byte-verified 1,048,576 keys before timing distributed operations. 64 B GET served 63,102/s on the PR, 78,682 on main, 67,101 on KiviDB and 52,681 on Valkey. PR GET PSS was 149.4 MiB, against 126.1 MiB for KiviDB and 124.2 MiB for Valkey. Failed NX and successful GETDEL used 4,096 timed keys per cell and had different rankings. These small timing samples do not qualify for extreme-tail conclusions.

Additional local peer runs cover KeyDB 6.3.4, DiceDB 1.0.0, Dragonfly 2.1.0 and Garnet 2.2.14 with the same driver and CPU budget. KeyDB and DiceDB both outpaced the PR on large DEL, while the PR led both on four-value MSET and hot INCR in that panel. Garnet's large DEL failed the expected integer in three configured 256 MiB runs and three configured 1 GiB runs. A separate fixture read back every byte before deletion and reproduced some zero counts at both 256 MiB and 1 GiB settings. This cell has no throughput ranking. Other successful cells retain their measurements.

## Counter, native access and memory

The direct counter handler uses the real store and decoded command. At one caller and four callers the paired median CPU ratios were 0.820 and 0.875. A 16-connection wire test checked the complete sequence of 131,072 increments and final TTL in every arm. Across six pairs the counter-only build/main CPU, P99 and P99.9 ratios were 0.976, 0.738 and 0.790. Across four supplementary independently copied executable pairs they were 0.980, 0.880 and 1.091. Only the directly observed formatter and allocation work has a stable attribution. The new success reply is appended after the atomic update and, where applicable, after the durable engine completes.

The 64-shard embedded comparison with official Kevy Embedded 7.0.0 holds the caller, host, key sequence, value validation, size and concurrency constant. At 1,048,576 keys, four callers, 16 B keys and 64 B values, ByteStore's full borrowed read delivered 6.627 million/s against 5.686 million/s. Successful take plus refill reached 2.857 million cycles/s against 2.265 million/s. Shared GETDEL at 26.879 vs 10.356 million/s measures mostly absent keys. One-caller successful take/refill measured 0.936× Kevy. On the generic Store<[u8;16], Vec<u8>> the four-caller million-key successful cycle delivered 0.839× Kevy. The reference comparison has two fresh processes per cell. The benchmark-specific contracts are documented in the embedded archive.

After deleting all but 1,024 of 1,048,576 resident 64 B values, an explicit ByteStore::shrink_to_fit reduced requested live bytes above empty-store control from 69,275,648 to 124,808. Candidate PSS before and after the call was 150,406 and 82,566 KiB. The baseline arm measured 150,424 KiB. The first trim took 35.71 ms across 64 shards, with subsequent refill at 498.20 ms vs 431.39 ms. At full cardinality the call took about 3.07 µs with no PSS reduction. At 131,072→60,000 keys, a single-shard rehash temporarily raised requested live bytes by 50%, compared with 3.1% with sixteen shards. The implementation acquires one shard at a time. The heap value addresses, deadlines and ownership survive the rehash. The caller chooses the maintenance window and the allocator determines physical page return.

One separately linked native application produced a four-worker stable cache workload 1.103× slower by paired wall time. A same-path base–candidate–base rebuild reproduced the baseline ELF byte for byte. Against the geometric mean of the two byte-identical baseline measurements in each block, eighteen paired blocks of the four-worker workload measured 0.942× wall, 0.995× CPU, and 0.994× P99. Each process ran 16,777,216 measured operations. Neither linking experiment establishes a general speedup or a universal no-regression guarantee.

## Durable writes and recovery

On existing verified files, the private bulk reader changed complete service reopen times for 4,096 × 16 KiB values from 163.96 to 84.85 ms and for 128 × 512 KiB from 138.80 to 63.58 ms. Paired median ratios were 0.496 and 0.456. A preliminary 8,192 × 64 B result was adverse (paired 1.053). In a separate 72-run control including empty startup, 8,192-key and 131,072-key recovery, the 8,192-key ratio was 0.839 and the 131,072-key ratio was 0.890. Empty-process startup was noisy. No writer call or durability mode changes with the decoder.

The real TCP Sync peer comparison used 96 fresh measured processes and a kill/reopen for every arm, checking every reply, mixed reads and recovered final values. For the shared key the recovered bytes must equal a legal writer-final value. At four independent connections writing 16 KiB the existing default Nazo single WAL reached 1,248/s, the existing opt-in four-lane layout 2,123, Redis Always 2,916, Valkey 1,802, Kevy Server 1,076 and KiviDB 1,144. With one shared key the corresponding throughputs were 796, 1,351, 2,820, 1,374, 1,339, and 1,567/s. These are matched successful-write and acknowledged process-recovery tests. The experiment used four connections with 16 KiB changing values. Engine-specific I/O-error publication and power-loss guarantees require their own evidence.

The separate NZSYNC/parallel layout trial measured four 16 KiB writers receiving 2.121× paired throughput on independent keys. Mixed read/write P99 increased 1.405× and small-database allocated disk rose from 12,288 to 1,060,864 B. Packing short single-WAL frames and packing only genuinely grouped short frames both failed common-path controls. Starting extents at 4 KiB saved small-database disk allocation but regressed the four-writer 16 KiB tail. Per-call Linux RWF_DSYNC was checked with 120 fresh WALs and 36,864 real synchronized batches. One 64 B × four-frame case used 1.104× CPU and 1.216× P99 vs writev + fdatasync. It would additionally need a separate prefix barrier for earlier unsynchronized writes. The normal synchronous path retains its existing ordering.

## Rejected hot-path implementations

* Input ownership was tested in three complete server builds with fragmentation, in-flight input caps, timeouts, condition failure and pipelining. For 32 successful 512 KiB SET NX commands, the warm variant removed all 16 MiB of measured payload copies. On the external runner the same candidate used 1.139× server CPU on failed NX in all four rounds. Four-value MSET used 1.504× CPU and 1.319× wall time, also in all four. The experiment adds a second input buffer, partial-frame state and a vectored receive path. It remains a research patch.
* Bounded extra socket reads, more generous per-turn receive capacity, stack MSET descriptors and moving conditional timestamp/response work all regressed some ordinary workloads. A distinct fixed-shape storage layout improved the four-reader uniform million-key case by 14.9%, but the mixed-length/TTL four-reader case lost 24.0% throughput and had 20.6% higher P99. Its mixed-length writes also regressed.
* Process allocator substitution made large DEL look faster in isolation. With the default jemalloc configuration, post-delete PSS grew from about 5.7 to 73 MiB. Eager discard and full refill were measured as counterexamples. The physical-page experiment and reactor scheduling review are documented separately below.

## Correctness and independent review

The PR's normal GitHub workflow exercises all supported feature configurations, workspace debug and release tests, clippy with warnings denied, Linux admission failures, Write prefix faults, directory sync retry, and bounded durable batches. A separate Linux runner ran AddressSanitizer with leak detection on the changed byte ownership and service codec paths. The same workspace's local address-only checks passed. Local LeakSanitizer could not run under guest ptrace restrictions, so the independent runner's result supplies that coverage.

Eight callers exercised the integrated server for 900 seconds per mode in two independent hosted jobs. Memory verified 81,012,841 commands and every integer from 1 to 11,573,263. Sync verified 5,636,918 commands, 805,274 unique increments, 112 checkpoints, final values and absence of deleted keys after SIGKILL/reopen. Process PSS at the end was 8,192 and 13,340 KiB. Sampled peaks were 19,516 and 32,096 KiB. Earlier local 180-second runs independently checked 5,730,438 Memory and 207,921 Sync commands. These are finite contended runs, with no inference about multi-day uptime.

The local thread-sanitized build rebuilt the Rust 1.100.0 standard library from the matching rust-src component. The byte-store suite passed all 26 tests and the service codec/engine suite passed its eight tests with a four-CPU allowlist and ThreadSanitizer enabled. The recorded checks use the instrumented test executables.

The Postcard regression compares valid and malformed lengths, truncation, trailing data and residual slices. An independent 23-case WAL corpus used both readers. Additional mixed-version crash controls exercised Write/Sync in both directions, with/without checkpoints, and checked an exact 512 KiB payload, persistent and expired keys and the absolute millisecond deadline. The broader seven-mode driver ran 42 kill/reopen checks. Reopened state matched the contract of each mode, including checked durable state at its barrier or checkpoint and an empty store for Disabled. In six counter fault injections, the live service never returned a successful counter or ran the pipeline suffix. Reopening yielded the old value after an unaccepted/partial frame and could yield the new value after a complete write followed by an error response, as the original failure contract permits.

The repository's formal acknowledged-prefix controller additionally passed 12/12 cases on the local ext4 volume, with 0 unrun. It used its clean source builds of Nazo and official Kevy Embedded, Redis 8.12.0 and Valkey 9.2.1, and external ACK cutoffs of 17, 257 and 4,097. It checked 17,486 complete ACKs and 384 recovered key slots. One kill at the 257 cutoff drained two more complete Nazo ACKs, and verified all 259. Eleven cases exposed one legal unacknowledged successor after reopening. An independent checker rejected six modified ledger/recovery controls. This closes the process-crash gate for these four exact engine configurations and this filesystem.

The preregistered observer diagnostic ran all four source-bound processes (32 phases) with fixed read work, persistent workers and the four timing/sampling modes. The offline acceptance validator verified all four receipts, counts, CPU boundaries and histogram data. This diagnostic characterizes measurement overhead. It does not issue a deployment ranking or close the remaining full performance matrix.

The trim path was reviewed and stressed independently across inline, heap and long-key hash tables, deliberate bucket/fingerprint collisions, heavily expired and surviving keys, concurrent multi-key transactions and trims. Race checks included 600,000 two-key writes, 600,000 checked snapshots and 60,000 trims. An independent 64-process run exercised cross-shard operations. The persistence archive contains its driver and per-process counts. No changed production path adds unsafe code. The findings apply to the exact sizes, workloads and hosts tested. Process-kill recovery and a finite soak leave hardware power interruption and long operating lifetimes open.

## Reproduction and evidence

All experimental patches are applied separately to their stated base. The production delta is the Git diff against `44325f294f171bded4c1c1d11e3caa9b88b9e24f`. Each archive includes the workload/source or points to the specific unmodified in-repository driver, executable identities, raw records and an internal checksum manifest.

| File | Contents |
|---|---|
| `local-evidence.tar.gz` | Local and hosted profiles, executable identities, six-engine confirmation, steady lifecycles, open-loop timings, working-set and mixed native controls |
| `embedded-evidence.tar.gz` | Nine embedded variants, official typed and binary reference comparisons, concurrency and allocation data |
| `persistence-evidence.tar.gz` | Writer variants, layouts, startup, codec and counter faults, embedded trim review |
| `official-crash-evidence.tar.gz` | Official four-engine acknowledged-prefix controller, reference build identity, all 12 cases, independent verification and six negative controls |
| `per-call-sync-evidence.tar.gz` | Per-call DSYNC vs separate write and sync, including real short writes and service recovery |
| `tcp-evidence.tar.gz` | TCP counter and MSET variants, owned input, fragmented peers, bounds and fault checks |
| `framing-evidence.tar.gz` | An exact final-frame allocation test at varied payload sizes, process memory, address moves and fragmented inputs |
| `mset-ablation-evidence.tar.gz` | Local 252-cell six-way build panel, 126 cells with the original ELFs, allocation counts, symbol and provenance checks |
| `mset-ablation-hosted.tar.gz` | The hosted same-path source-factor builder and workload used to isolate the MSET regression signal |
| `queue-evidence.tar.gz` | Reactor ready-queue ordering, per-connection actual/scheduled latency, paired raw trials and protocol checks |

### Reactor scheduling experiment

A source review found that the reactor processes a connection with a buffered pipeline before connections newly reported as ready in the same iteration. An isolated candidate reversed these two disjoint groups and still served each connection once per turn. Instrumentation counted no such reordering opportunities in 25,002 ordinary P1 turns. The mixed and overloaded controls recorded 11,081 and 15,491 overlapping turns respectively. A different binary with instrumentation disabled was used for timing.

Four reversed pairs per profile sent 100,000 short GETs per process while a second connection received 133,312 or 266,656 full 32 KiB values. The timing driver checked every reply against its expected bytes. A separate connection turnover and half-close test checked final counter state. For the fast client under mixed load, prioritizing newly ready peers reduced median send-to-reply P50 and P99.9 to 0.620× and 0.676× integrated-PR time. Planned-to-reply P99.9 increased to 1.781× (three adverse pairs) and the slower peer's scheduled P99.9 rose to 1.156×. Each set of 32 slow responses shares its batch send timestamp. There were 4,166 mixed and 8,333 overloaded batches, too few for batch-level P99.9. Overloaded fast-client scheduled P99.9 was 2.328× with a broad range. The candidate stays outside production. It improved part of the service interval without meeting the actual offered-work criterion.

### Allocation at the end of a large RESP frame

Four 512 KiB values plus keys and framing form a 2,097,302-byte command in the fixture. A general candidate tried exact growth when the decoder already knew that the final bulk value would end just beyond the current large-buffer capacity. No command name or key shape was special-cased and idle capacity limits stayed the same. Over four diagnostic processes, none of 124 final requests fit the old allocation's reported usable size. All 124 baseline growths to 4 MiB kept the original address, versus 100 of 124 for exact final growth. An address change counts neither physical copies nor kernel remaps separately. In the separate timed runs, four 512 KiB values cost 1.256× wall time and 1.294× CPU with 0.925× PSS. Adding 512 B per payload also regressed, as did complete cold and warm request lifecycles. Twenty-four connections announcing 64 MiB without payload caused zero large allocations in either server. The default buffer growth remains preferable for these mixes.

### Immediate release of large physical pages

The standalone Linux allocator experiment intercepted exactly 512 KiB Rust allocations with alignment at most 4 KiB and forwarded other layouts to the system allocator. Four strategies covered ordinary allocation, immediate jemalloc purge, mmap/munmap per payload and bounded retained virtual mappings with immediate MADV_DONTNEED. Besides glibc, both 32- and 128-slot cache sizes were measured. After releasing a 64 MiB bank, mincore observed all 16,384 retained pages as mapped and none resident. Each read-back check confirmed zeroing and refilled binary values. Forcing discard to fail exercised immediate munmap fallback on all 1,028 attempts.

Twenty physical-memory processes and 60 real TCP cells exposed the refill cost. The 128-slot experiment reduced DEL wall time to 0.619× glibc while taking 1.164× CPU. A 2,048-cycle fill/read/delete test measured 0.942× wall and 1.048× CPU with similar ending PSS. The isolated refill needed 32,768 minor faults and 163.1 ms versus 54.2 ms for glibc reusing resident pages in that isolated fixture. The actual Nazo + glibc server also returned to approximately 2 MiB PSS. The experiment verifies that a capped virtual-address cache can release physical memory immediately. The tested policy misses the project's common-path CPU/cost goal and would require a global allocator specialized to one size.

Run `python3 research/full-path-44325/summarize.py` from the repository to check the local archive's member hashes and reproduce the main throughput tables. The archived `hosted-workflow.yml` records the one-PR hosted build, Linux sanitizer, verification and soak configuration as executed.
