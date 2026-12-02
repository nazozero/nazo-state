# Reproduce and evidence map

Production must remain `1be418ac11b1df90e8291968b74f0a56ea16e70f`. Restore this research directory on a clean checkout of that production tree. Research binaries are a separate workspace; root source, root Cargo.lock, defaults and persistence format are unchanged.

```sh
rustup toolchain install 1.100.0
cargo +1.100.0 build --release --locked --manifest-path research/phase2/harness/Cargo.toml --bins
cargo +1.100.0 build --release --locked -p nazo-state-server
cargo +1.100.0 rustc --example reliability_probe --release --features persistence --locked -- --cfg write_candidate
python3 acceptance/build_references.py --help
# Use the exact commands/refs in identity/reference-build.json; refs at /root/phase2-refs.
```

Rust 1.100.0, Edition 2024, release thin LTO/codegen-units=1 for the interface/typed probes. Root probe/server retain the production release profile. Defaults are not silently unified. Raw argv, ELF SHA-256, machine affinity and Cargo.lock hashes are in each plan/receipt; binaries were normally copied between hosts, never Base64 transported. Downloaded crate archives were checked against Cargo.lock and every unpacked file checked against that archive on build hosts. B's copied client ELF comes from A/C; missing client registry sources on B are not claimed as a local build.

Each command creates a new output directory and takes `/tmp/nazo-phase2-93.lock`; do not overlap builds, servers or measurements on that machine. Give it at least six allowed logical CPUs; actual per-role pinning is in the plan. Fixed key streams use round seed 78191+round. Short cases are intentionally not hour-long tests.

```sh
# Original core driver is preserved byte for byte; it is the source of the initial plan hash.
python3 research/phase2/run-core-v1.py native --rounds 6 --out /root/phase2-native-core
python3 research/phase2/run-core-v1.py typed --rounds 6 --out /root/phase2-typed-core
python3 research/phase2/run-core-v1.py network --rounds 6 --out /root/phase2-network-core
# Do not use the old driver's reliability mode for four-core results: it inherits one CPU.
python3 research/phase2/run.py reliability --rounds 6 --out /root/phase2-reliability-corrected
python3 research/phase2/run.py typed --cells research/phase2/matrices/typed-sync.json --mode sync --total 4096 --rounds 6 --out /root/phase2-native-sync
python3 research/phase2/run.py native --cells research/phase2/matrices/native-length.json --total 1048576 --rounds 6 --out /root/phase2-native-length
python3 research/phase2/run.py native --cells research/phase2/matrices/native-coverage.json --rounds 2 --out /root/phase2-native-coverage
python3 research/phase2/run.py typed --cells research/phase2/matrices/typed-coverage.json --rounds 2 --out /root/phase2-typed-coverage
python3 research/phase2/run.py network --cells research/phase2/matrices/network-coverage.json --rounds 2 --out /root/phase2-network-coverage
python3 research/phase2/run.py network --cells research/phase2/matrices/network-persist.json --mode sync --total 4096 --rounds 6 --out /root/phase2-network-sync
python3 research/phase2/run.py network --cells research/phase2/matrices/network-persist.json --mode write --total 4096 --rounds 6 --out /root/phase2-network-write
python3 research/phase2/run.py network --cells research/phase2/matrices/network-default.json --mode default --rounds 2 --out /root/phase2-network-default
python3 research/phase2/run.py native --cells research/phase2/matrices/network-default.json --executable research/phase2/harness/target/release/phase2-default --mode default --total 1048576 --rounds 6 --out /root/phase2-native-default
python3 research/phase2/open-run.py
python3 research/phase2/cost-run.py
python3 research/phase2/lifecycle-trace.py
python3 research/phase2/network-io.py
python3 research/phase2/identity.py
# Pure analysis; no performance rerun:
python3 research/phase2/report-tables.py
```

`run.py` received an optional executable-path selector after the first extension runs; their original driver hash is retained in plans and matched by run-extensions-v2.py. Exact invocation lines are present per process. `run-core-v1.py` preserves the original baseline driver. `generate-default.py`/`generate-diagnostic.py` derive the new diagnostic source from the pinned interface/typed source; they do not edit the engine. The default native adapter uses official Config::default within the same core,persist-only build. This does not enable the additional official default Cargo features (index/text/vector/replicate/listener/tier/streams-geo); no full-default-features performance qualification is claimed. The primary paired adapter uses 256 shards/manual reaper on both sides. The diagnostic changes only fixture construction threads. The open client is the #75 `service-load` with P50 and first >1ms event recording added.

| Evidence | Content / use |
|---|---|
| `phase2-native-core`, `phase2-native-length` | 12 six-pair cells, then the same ELF with 1,048,576 operations for three decision-relevant cases |
| `phase2-native-coverage`, `phase2-typed-coverage` | Two-pair exploratory breadth, not stable-winner certification |
| `phase2-typed-core` | Full native-object lifecycle and same packed-bytes control |
| `phase2-native-sync` | Same successful byte writes + clean reopen, 1/4 callers, 64B/4KiB; P99.9 under-populated |
| `phase2-network-core`, `*-coverage`, `*-default` | Loopback common client, separate rate/tail, configured Memory vs official default |
| `phase2-network-sync`, `*-write` | Actual server argv and ELF; healthy successful ACK paths, not complete equivalent failure semantics |
| `phase2-reliability-core` | **UNQUALIFIED four-core attempt**, single inherited CPU; preserve rather than pool |
| `phase2-reliability-corrected` | All workers allowed the same four selected CPUs; barrier/checkpoint/allocation/clean reopen costs |
| `phase2-network-open` | 72 actual bounded-queue fixed-arrival runs; per-stage tails, drops, drain and component memory |
| `phase2-native-cost` | 24 same-ELF seeding interventions, 8 allocation passes, 6 strace controls; software-only diagnostics |
| `phase2-lifecycle-trace` | 2 free-stack controls + 3 complete lifecycle syscall controls; timing is tracing-perturbed |
| `phase2-network-io` | 6 traced server runs, same 1,024 preload + 4,096 operations, counts include final oracle |

All completed process JSONL are retained; original detailed histograms are compressed in `raw.jsonl.gz`. Environment capture is compressed to avoid repeating CPU/mount dumps in reports. `summary.json`/`pairs.json` are deterministic derivatives, including every adverse round and extrema. `TABLES.csv` also includes component CPU, sample counts and min/max. Baseline oracles check final states, returned values/counts and expiry conditions; clean reopen verifies typed Sync states. They are not substitutes for the inherited independent correctness/fault audits.

The interposed allocation counter uses C11 atomic counts and a preinitialized real clock pointer. It records only between the driver's first/second CPU clocks, with per-worker scope for interface and aggregate scope for typed. Its timings are not benchmark results. `strace -k` outputs ELF file offsets; for the diagnostic ELF the executable PT_LOAD has `vaddr-offset=0x1000`. The retained `program-headers.txt` and `free-symbolized-corrected.txt` document translation before addr2line. Treating those raw offsets directly as VM addresses would incorrectly name unexecuted code.

No production change is proposed for merge by this checkpoint. Do not interpret this branch's CI as an independent performance audit.
