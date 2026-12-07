# TCP and persistence measurements

Baseline `fa058c811984f910eafbca410b28c033d760a0de` and working candidates were built on x86_64 Linux with Rust 1.100.0, release, thin LTO, one codegen unit and release debugging disabled. The raw TCP CSVs retain each binary identity. The first implementation used the ordinary guarded append. The second prebuilt a blind permanent SET frame with a single reserve before the shard lock and kept append and publish together under the guard. Both data sets are intermediate, and later source changes require a new executable run to transfer claims to a release.

| Binary | SHA-256 |
|---|---|
| Production baseline | `6ce97e4da717c39b3d331fd566ea2f4f071813e172b91753a8c907597e9ae2b7` |
| First candidate | `a3e0ac9e19a5ed0a3e6ce9f88dc473b7a98dd7a28188d073023b1849a85478ee` |
| Second candidate | `e52270786964a8ab18173329df235d7b4e5b7cdcdcd038573b059fccef7f7632` |

## Protocol

Each row in the raw TCP CSV represents one fresh server. Six alternating A/B and B/A pairs run per workload on loopback. Each four-caller SET test uses 256 timed ACKs and 32 warmups per connection with 16 KiB payloads. All callers send either the same value or unique sequence numbers. Shared and independent keys exercise the same client. The server uses CPUs 0–3, with one client thread on each of 4–7. Data files are on ext4. The original queue driver is extracted from the versioned `research/full-path-44325/queue-evidence.tar.gz`. It uses one server CPU and separate client send and receive CPUs. It validates each RESP frame. Two scheduled streams run for 12,000 small GETs at 25 µs intervals alongside batches of 32 GETs returning 32 KiB each. The mixed/loaded batch interval is 600/300 µs. P1 measures ordinary closed-loop GET.

Raw times are nanoseconds. Each table row in the paired files reports median absolute values and the median of the six within-round candidate/main ratios. These operations can yield different ratios under uneven machine load. Throughput includes the final reply. PSS is sampled after the workload. The CPU column sums server-thread CPU nanoseconds including setup commands and warmup. The short screen can resolve large effects, but disk scheduling, task placement and neighboring jobs contribute to pair variance. Use the min/max pair ratios and directional counts. Scheduled and actual-send latency are separate in the queue results.

Run `python run.py MAIN_ELF CANDIDATE_ELF EXT4_TEMP > samples.jsonl`, then `python summary.py samples.jsonl raw.csv paired.csv`. The ext4 temporary directory must have room for the journals. Both binaries use the same Linux ABI and host.

## Failure and recovery

The Linux service suite validated 17 unit tests and 8 TCP integration tests. The latter include exact absolute TTL roundtrips, oversized-payload return refusal and single-transition expiry under concurrent clients. The service fault runner exercised Memory/default Sync/explicit Sync/Write, verified state after SIGKILL, and injected EIO into NZSYNC. A failed barrier suppressed subsequent pipelined work and failed reads from another connection. The Linux admission runner reported 26 cases.

The embedded fault receipts in `faults/` include 12 bounded multi-key put/delete faults, 19 Write phases plus two constructed suffix/corruption controls, and a parent-directory sync failure and retry. Tests inspect the actual WAL before and after recovery. The examined suffix may already be durable after post-sync EIO. These are process and syscall fault tests on a virtualized ext4 volume. The receipts identify each tested ELF.

The embedded comparison in `../persistence/` compiles one harness against the main and candidate release rlibs. Four threads make one synchronous API call per payload. The harness checks predecessor sets and final reopened bytes. The reopen benchmark reads one identical pre-seeded WAL (4,096 16 KiB values), verifies its checksum on completion and checks every recovered key and value after timing. The seed and repeated opens warm the page cache. The generic main opener and explicit clocked byte opener have distinct behavior. The candidate run uses its clocked byte opener. The implementation shares the parser with its default opener. CPU for puts sums timed worker-thread CPU. Open CPU records the calling thread. PSS and high-water RSS are process observations.

## Frozen runtime

The final files target runtime `eb7cdb91c6a353f0f9b05a5a2e8ebf15c098f688`. Builds used fresh detached working trees, the pinned toolchain and isolated Cargo target directories. The source tree IDs, rlib and server ELF digests, host architecture and filesystem are in `freeze-identity.txt`. The baseline release ELF was byte-identical to the one used in both screens.

- `final-raw.csv` and `final-paired.csv` cover 144 server processes. Four-caller shared changing Sync shows paired throughput 1.073× main and P99 0.882× main. For identical hot values the ratios are 0.930× and 1.107×. Independent changing Write throughput is higher in all six pairs and P99 is lower in all six (medians 1.059× and 0.802×). The shared changing Memory P99 rises in five of six short samples (1.851×), and shared changing Write throughput falls to 0.878×. The mixed/loaded fast scheduled P99.9 ratios are 1.036×/0.889×. The raw files show substantial run-to-run dispersion.
- `../persistence/final-raw.csv` and `final-paired.csv` include 156 embedded process runs. Every write trial also verified successful old-value chains and the final value after reopening. Each of the six open rounds exercises main generic, main explicit, candidate default and candidate explicit. Standard candidate Write/Sync opens took median 51.39/46.66 ms for the 4,096 × 16 KiB fixture. Original generic main took 125.73/113.01 ms, original explicit main took 56.69/48.10 ms. For embedded hot changing Sync, medians for main generic, main explicit, and candidate were 3,552/4,467/3,903 calls/s and P99 4.554/3.370/4.324 ms. The old explicit path remains an important comparator.
- `../persistence/final-checkpoint.csv` contains six matched pairs per fixture. For 131,072 × 24 B, median wall time was 40.99 ms main and 10.53 ms candidate. CPU was 36.83/7.59 ms. PSS immediately before save was 29,818/12,494 KiB and additional peak RSS during save was 8,708/4,624 KiB. For 4,096 × 16 KiB, wall time was 136.75/98.71 ms and additional peak RSS was 66,636/65,680 KiB. For each pair both snapshot files have the same length. Every key and byte was verified after reopening the snapshot. The process resets its own Linux RSS high-water mark immediately before timing. `persistence/checkpoint.rs` and `persistence/run_checkpoint.py` implement the protocol.
- `freeze-faults/` records frozen Rust suites, every syscall probe, 26 admission controls and the four service policies plus Write prefix failure. `churn.py` adds a deterministic state oracle independent of the store. Each epoch issues 1,088 checked updates/reads, then validates all 256 binary keys including their TTL states. It exercises 12 command paths, short/long keys, payloads from empty to 16 KiB, 0/1/many changes and repeated batch keys. Write and Sync checkpoint once each epoch, acknowledge another 64 commands before SIGKILL, and reopen at every eighth epoch. Memory keeps its process alive across the entire run.


The 256-epoch frozen churn run completed 835,584 checked application commands across the three deployment modes, plus value and TTL verification passes. Each Write and Sync process was terminated eight epochs after open and the acknowledged suffix was checked on reopen, for 64 verified persistent restarts. Memory kept one process for all 256 epochs. In the recorded workload epochs, Memory used 2,056–2,506 KiB PSS, Write 2,082–2,932 KiB, and Sync 2,442–3,629 KiB. The FD/thread counts remained 17/5, 9/1 and 20/5 respectively. Measured epoch elapsed times summed to 3.34, 5.31 and 119.26 seconds.

The extended TCP confirmation uses 2,048 timed SETs per connection (8,192 per fresh server) in six alternating pairs per workload. Reproduce with `TCP_PUTS_PER_CALLER=2048 TCP_CASES=memory:shared:changing,write:shared:changing,sync:shared:same` in the environment before calling `run.py`.

In those longer paired TCP runs, shared changing Memory throughput was 0.961× baseline and P99 1.158× (higher in five pairs), with P99.9 at 1.416×. Shared changing Write throughput was 0.943× and P99 1.340×. Shared identical Sync throughput was 1.037× and P99 0.951×. Candidate PSS was higher in every pair in all three workloads. The separate process medians rose by 144, 226.5 and 330 KiB for Memory, Write and Sync.

## Final transaction runtime, 6189b0f0

The independent release build from source tree `5e49b5da09e232fb1aa0c06249a4068d8bfd60f3` produced SHA-256 `d9852136d4cb8df6057cc3ee2d6960930bc64fb62bee62c8cd042a4686cf405f`. `6189b0f0-identity.txt` records both executable identities and the compiler. `6189b0f0-raw.csv` contains 36 fresh processes with 294,912 timed 16 KiB ACKs. `6189b0f0-paired.csv` records six within-round ratios for each workload as median, range and directional count.

| Shared key workload | Main → candidate median calls/s | Paired throughput (range) | Paired P99 | Paired P99.9 | Process PSS KiB, main → candidate |
|---|---:|---:|---:|---:|---:|
| Memory, changing value | 77,169 → 78,176 | 0.896 (0.611–1.126) | 0.995 | 0.960 | 1,517.5 → 1,671.5 |
| Write, changing value | 52,065 → 42,233 | 0.872 (0.747–1.877) | 1.520 | 1.032 | 1,359.5 → 1,700 |
| Sync, identical value | 2,309 → 2,311 | 0.980 (0.966–1.071) | 1.018 | 0.878 | 1,701 → 2,021.5 |

On the final runtime, shared changing Write P99 went from a median 169 to 286 µs and increased in five of six pairs. The range of paired P99 ratios was 0.402–2.145. Memory throughput fell in five of six pairs even though the independent process medians were 77,169 and 78,176/s. PSS rose in all 18 pairs. These paired timings, the earlier longer-window runs, and the identical-ELF controls document the uncertainty of exact effect sizes on the shared host. The paired results apply to this CPU allocation, concurrency, payload and ext4 device.

`transaction_reopen.py` sent two-key MSET, duplicate-key MSET, two-key DEL and duplicate-key DEL to the final real TCP server after a checkpoint. Each acknowledged command added exactly one complete frame. The driver inspected its length, complemented length and CRC, checked the full visible state, killed the process and verified the final state on fresh open. In each of Write and Sync, 20 deliberately incomplete headers or payloads reopened to the exact preceding transaction state and corresponding WAL prefix. A complete frame with a changed payload byte failed to open and retained its on-disk bytes. `6189b0f0-transaction-reopen.json` reports each offset; `6189b0f0-service-faults.json` covers the separate pipeline, SIGKILL and failed-barrier checks. Reproduce the final frame checks with `python transaction_reopen.py SERVER_ELF EXT4_TEMP OUTPUT_JSON`.

The preceding corrected tree, its separate embedded comparisons, and the A/A plus single-source-change TCP experiments are documented in [corrected-review.md](corrected-review.md).

## Final record-contract revision

Removing the host prototype and adding field projection produced the identical TCP executable at f399853b and 6189b0f0. Both use candidate SHA-256 d9852136d4cb8df6057cc3ee2d6960930bc64fb62bee62c8cd042a4686cf405f and the same main executable. All three sessions remain separately available. The last repeated the six-pair matrix after local workspace release testing had finished. For identical executables, the 18 paired medians for Memory, Write and Sync respectively were 0.955, 0.986 and 1.033 for throughput, and 1.094, 1.047 and 0.969 for P99. Small-dataset PSS was higher in all 54 pairs, with within-mode median ratios 1.102, 1.243 and 1.168. All 884,736 timed replies are represented. [Same-binary results](same-binaries-summary.csv) · [Independent session](f399853b-repeat-raw.csv) · [Checked binary identities](f399853b-identity.txt) · [Final transaction/reopen checks](f399853b-transaction-reopen.json)
