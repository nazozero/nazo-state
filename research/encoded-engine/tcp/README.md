# TCP and persistence measurements

Baseline `fa058c811984f910eafbca410b28c033d760a0de` and working candidates were built on x86_64 Linux with Rust 1.100.0, release, thin LTO, one codegen unit and release debugging disabled. The raw and paired CSVs retain each binary identity. The first implementation used the ordinary guarded append. The second prebuilt a blind permanent SET frame with a single reserve before the shard lock and kept append and publish together under the guard. Both data sets are intermediate, and later source changes require a new executable run to transfer claims to a release.

| Binary | SHA-256 |
|---|---|
| Production baseline | `6ce97e4da717c39b3d331fd566ea2f4f071813e172b91753a8c907597e9ae2b7` |
| First candidate | `a3e0ac9e19a5ed0a3e6ce9f88dc473b7a98dd7a28188d073023b1849a85478ee` |
| Second candidate | `e52270786964a8ab18173329df235d7b4e5b7cdcdcd038573b059fccef7f7632` |

## Protocol

Each row in the raw TCP CSV represents one fresh server. Six alternating A/B and B/A pairs run per workload on loopback. Each four-caller SET test uses 256 timed ACKs and 32 warmups per connection with 16 KiB payloads. All callers send either the same value or unique sequence numbers. Shared and independent keys exercise the same client. The server uses CPUs 0–3, with one client thread on each of 4–7. Data files are on ext4. The original queue driver is extracted from the versioned `research/full-path-44325/queue-evidence.tar.gz`. It uses one server CPU and separate client send and receive CPUs. It validates each RESP frame. Two scheduled streams run for 12,000 small GETs at 25 µs intervals alongside batches of 32 GETs returning 32 KiB each. The mixed/loaded batch interval is 600/300 µs. P1 measures ordinary closed-loop GET.

Raw times are nanoseconds. Each table row in the paired files reports median absolute values and the median of the six within-round candidate/main ratios. These operations can yield different ratios under uneven machine load. Throughput includes the final reply. PSS is sampled after the workload; the CPU column sums server-thread CPU nanoseconds including setup commands and warmup. The short screen can resolve large effects, but disk scheduling, task placement and neighboring jobs contribute to pair variance. Use the min/max pair ratios and directional counts. Scheduled and actual-send latency are separate in the queue results.

Run `python run.py MAIN_ELF CANDIDATE_ELF EXT4_TEMP > samples.jsonl`, then `python summary.py samples.jsonl raw.csv paired.csv`. The ext4 temporary directory must have room for the journals. Both binaries use the same Linux ABI and host.

## Failure and recovery

The Linux service suite validated 17 unit tests and 8 TCP integration tests; the latter include exact absolute TTL roundtrips, oversized-payload return refusal and single-transition expiry under concurrent clients. The service fault runner exercised Memory/default Sync/explicit Sync/Write, verified state after SIGKILL, and injected EIO into NZSYNC. A failed barrier suppressed subsequent pipelined work and failed reads from another connection. The Linux admission runner reported 26 cases.

The embedded fault receipts in `faults/` include 12 bounded multi-key put/delete faults, 19 Write phases plus two constructed suffix/corruption controls, and a parent-directory sync failure and retry. Tests inspect the actual WAL before and after recovery. The examined suffix may already be durable after post-sync EIO. These are process and syscall fault tests on a virtualized ext4 volume. The receipts identify each tested ELF.

The embedded comparison in `../persistence/` compiles one harness against the main and candidate release rlibs. Four threads make one synchronous API call per payload; predecessor sets and final reopened bytes are checked. The reopen benchmark reads one identical pre-seeded WAL (4,096 16 KiB values), verifies its checksum on completion and checks every recovered key and value after timing. The seed and repeated opens warm the page cache. The generic main opener and explicit clocked byte opener have distinct behavior. The candidate run uses its clocked byte opener; the implementation shares the parser with its default opener. CPU for puts sums timed worker-thread CPU. Open CPU records the calling thread. PSS and high-water RSS are process observations.
