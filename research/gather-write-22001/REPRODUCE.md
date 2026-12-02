# Reproduction and identities

Production base: `1be418ac11b1df90e8291968b74f0a56ea16e70f`.
Runtime candidate: `e7a4721668e67b3221c5723d8b06272d0d1c7a23`.
Rust 1.100.0 (`0ef1bc386`, LLVM 23.1.5), Edition 2024, root release profile
thin LTO / one codegen unit / debug=1, default system allocator, secure default hash.
No RUSTFLAGS, feature, dependency or configuration changes between the builds.
Root Cargo.lock SHA256:
`9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02`.

The C host compiled the candidate as a patched base worktree before its commit;
its runtime file SHA256 is exactly the committed `src/journal.rs` blob:
`72a1a8bc1a7788aa5ee6aa960f656c51d1d147277f34536a85fdd44b48847496`.
No claim that a stale checkout HEAD alone identifies the measured executable.
Both resulting ELF files were copied unchanged to all measurement hosts.

|Probe ELF|SHA256|
|---|---|
|base|9522c2464da9f98d55bbbabbedfb67168946abcd4483fce6a958ae3efa0fee95|
|candidate|2a62dd0cc1b82ffa7627451dc29c5c4f30f0260a9abcfb3221ef1411d0372c0a|

```sh
# In each clean checkout (baseline and candidate):
cargo +1.100.0 rustc --example reliability_probe --release --features persistence --locked -- --cfg write_candidate
# On candidate:
cargo +1.100.0 test --workspace --all-features --locked
cargo +1.100.0 build --release --workspace --locked
python3 research/gather-write-22001/correctness.py
```

`correctness.py` retains the actual test/server ELF and source hashes. It runs the
inherited Write and dynamic multi-key faults, directory-sync retry, service
admission and RESP/ACK controls. `identity.py --compatibility` additionally
reopens baseline WAL with candidate and candidate WAL with baseline. These
checks use real files and SIGKILL, not a physical power-cut certification.

Copy the two probe executables as `/root/gather-measure/{baseline,candidate}`.
Run one panel at a time on each host; never run tracing alongside a timing panel:

```sh
# A: cnb-2oa
python3 research/gather-write-22001/run.py sync --baseline /root/gather-measure/baseline --candidate /root/gather-measure/candidate --cpus 246,247,248,249 --output /root/gather-measure/sync.jsonl
# B: cnb-4dv
python3 research/gather-write-22001/run.py write --baseline /root/gather-measure/baseline --candidate /root/gather-measure/candidate --cpus 206,207,208,209 --output /root/gather-measure/write.jsonl
# C: cnb-p57
python3 research/gather-write-22001/run.py controls --baseline /root/gather-measure/baseline --candidate /root/gather-measure/candidate --cpus 48,49,50,379 --output /root/gather-measure/controls.jsonl
# C, only after controls finish:
python3 research/gather-write-22001/trace.py --directory /root/gather-measure --cpus 48,49,50,379
# B, only after Write panel: targeted replication of adverse controls
python3 research/gather-write-22001/replicate.py
```

No preload or strace in measured pairs. The unchanged probe generates random keys
and byte values from each shared seed; the default hash seed remains randomized.
All writes operate on a fresh directory, 1024 preloaded keys, and preserve the
same history and final workload size. Concurrent last-writer ordering can differ.
Work CPU includes all workers, final barriers and requested checkpoints. Startup
and preload are outside this interval; drop and recovery wall times are separate
fields. This is not complete lifetime CPU accounting. All expected final values
are checked after normal reopen. Untimed throughput, per-API timing and allocation
passes are separate; no metric is substituted across their measurement boundaries.

Copy `*.jsonl` into `evidence/*-pairs.jsonl`, retain each identity receipt, then:

```sh
python3 research/gather-write-22001/summarize.py
python3 tools/source_manifest.py check
```

`TABLES.csv` includes maintenance, disk, drop and reopen values. `PAIRS.json` uses
per-round ratios before taking medians. Raw rows retain all outliers and commands.
The short/long maintenance replication uses 16384/262144 total operations and is
identified by `ops`; never combine them as interchangeable samples.

These are the same three 8-CPU-quota KVM/EPYC environments as #93, with overlayfs.
Fresh small environment/ELF receipts are retained here. Physical-core exclusivity,
hardware PMU, real power loss, long-term bounds and full competing products are
not requalified by this targeted candidate experiment.
