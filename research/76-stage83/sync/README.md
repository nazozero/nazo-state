# Stage 83 independent Sync service panel

Candidate on Draft PR #76 is ce9613752e4dcde5eaca050302e612e53300a7e2. Historical Sync service is fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746. All builds are from clean detached pinned Git source. Original core and service code were untouched. cnb-igu used one server guest CPU and four distinct logical client CPUs on five different visible core IDs. Main controller and memory sampler are included in client process CPU. Physical exclusivity, hidden quota ancestors and host interference are unknown.

## Measured boundary

Each arm/cell has five newly started, independent server processes. Fixed command counts and alternating/two-arm or rotating/four-arm order precede the first result. All commands use local TCP RESP2, the same checked client and the same affinity mapping. Server/server children and all client threads have the same permitted CPU budget across arms. Primary fixed-work timing is closed loop. It times there-and-back response batches/requests only in the latency pass. The software does not measure internal command execution or an independent producer/queue. CPU is also retained in latency passes to expose observer cost separately. Measured client CPU includes Python protocol generation/validation, the memory sampler and scheduling, which is not a core CPU measurement.

- Reads cells 0 and 1 repeat F's 128-position, 64 existing, 1-byte object alternating hit/miss trace, exact checked template batch depth 32. 262,144 commands per process. Each process runs a fresh server from a separately prepared/copied quiescent original Sync directory. Local protocol population is 64 keys in that case. F smoke operated on the same template but 65,536 commands per process and two pairs.
- A separate Pipeline32 tail pass preregisters 3,200,000 commands per process, 100,000 complete batches. Batch response latency runs from attempted send to validated full batch and is not divided by 32. Its new immutable plan supplements the separately collected p32 throughput runs.
- Reads cells 2 to 7 are a four-caller, 8,192-populated-key, depth 1 all-hit extension, at 64B and 4KiB. 131072 commands per process. Each latency cell alone clears 100k response count for P99.9. Read-only phase does not test journal barriers.
- Sync cells use three latency cells and one throughput cell over 1 and 4 callers, 64B and 4KiB payloads, 1,024 populated keys. Timed 1,536 SETs replace existing keys with distinguishable sequence-stamped payloads. Each caller has one outstanding command. Assertions check exact ACKs, verify every live payload, quiescent shutdown, then verify every key after reopen. Nazo has no external graceful shutdown handler and receives SIGTERM after all ACKs, with no in-flight work. Redis/Valkey exit gracefully. This is a completed-write reopen check, separate from the official crash qualification.
- Each reference uses official pinned source/allocator, 1 I/O thread, disabled snapshots and auto AOF rewrite, no eviction, AOF always, no appendfsync suppression on rewrite, configured hz=20. Settings were read back before each process and its reopen via CONFIG GET. Nazo has fixed 50 ms maintenance and 250 μs connection rotation between commands. Redis/Valkey are compared on successful synchronous single-key replacement and full end-state reopen. Actual group-sync behavior across simultaneous requests may differ. No equivalence of fault handling, publication ordering, SIGKILL ledger threshold or physical power loss is inferred.
- No throughput-mode tail is substituted. Timed Sync write count is 1,536 per process and P99.9 is unavailable. No warmup/sample pooling. RSS/PSS is same-tick server and combined sampled peak over steady work plus endpoints. Checks after live work and after reopen are excluded from measurement and included in lifecycle CPU and wall. Shared read seed image construction is excluded from per-row lifecycle, while the per-row image copy is included.

The two Nazo executables use the same Rust 1.100.0 target, thin LTO and one codegen unit, with the tracked profile's debug-info difference preserved (candidate debug = 1 and historical default absent). GNU size text 547,922 B versus 1,525,740 B. Release dependency archive and extracted source verification reused F's acceptance procedure after the build. Both locked service graphs contain 25 registry archives and no local Cargo configuration files were found. The first registration reads-plan.json was superseded with zero launched rows while waiting on the timed-work lock. reads-v2-plan.json records the copied read seed design before any workload ran. The change avoids repeating identical untimed Sync population for every read process. The original no-row plan and empty file remain on cnb-igu for audit. No result was replaced.

## Reproduction

Run on Linux in a new directory with an available C compiler and Rust 1.100.0. This reproduces the same relative layout. Adjust CPUS in wire83.py *before* registration only if another guest allocation requires it. These commands do not remove existing measurements. Validate locked dependencies in the local Cargo cache or fetch them before the offline build.

~~~sh
A=/workspace/nazo-stage83-sync
mkdir "$A"
git init -q "$A/repo"
cd "$A/repo"
git remote add origin https://github.com/nazozero/nazo-state.git
git fetch --filter=blob:none --depth 1 origin ce9613752e4dcde5eaca050302e612e53300a7e2 fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746 34b21e22ab81428acd158a8cb513801427c473c4
git checkout --detach ce9613752e4dcde5eaca050302e612e53300a7e2
git worktree add --detach "$A/base" fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746
git worktree add --detach "$A/panel" 34b21e22ab81428acd158a8cb513801427c473c4
printf '\n/research/75-service/target/\n**/__pycache__/\n' >> .git/info/exclude
python3 tools/source_manifest.py check
cargo +1.100.0 build --release --locked --offline -p nazo-state-server
cargo +1.100.0 build --release --locked --offline --manifest-path "$A/base/research/75-service/Cargo.toml" --bin nazo-service-research
python3 acceptance/build_references.py --output "$A/refs"
cd "$A"
mkdir preseed wal
# Place this evidence's wire83.py and summarize83.py here.
python3 wire83.py plan --which reads --plan reads-v2-plan.json
python3 wire83.py plan --which sync --plan sync-plan.json
python3 wire83.py run --plan reads-v2-plan.json --output reads-v2.jsonl
python3 wire83.py run --plan sync-plan.json --output sync.jsonl
python3 plan-pipeline83.py pipeline-tail-plan.json
python3 wire83.py run --plan pipeline-tail-plan.json --output pipeline-tail.jsonl
python3 summarize83.py
~~~

The lab may run both panels simultaneously as separate controllers. Their data-bearing operations, setup, quiescent shutdown and verification use the existing /tmp/nazo-state-round5-timing.lock so only one panel measures at a time. Each plan checks executable hash on each row and authenticates its wrapper, inherited wire client, pinned locks, criteria and candidate source-manifest. The official server panel additionally rechecks all tracked official source files against the fresh reference build receipt. No server ELF, full raw diagnostic log, or build archive is included here. Full source manifests and raw logs remain at the original container paths. The retained JSONL files are compact per-run numerical/result receipts, not network captures.

## Evidence

For single GET, candidate and historical Sync Engine::get both delegate to DurableStore::read. Single-key EXISTS still takes that ordinary read; only distinct multi-key EXISTS uses candidate dynamic snapshot. See candidate engine.rs:85,259,409 and baseline engine.rs:87,261,433. The batch P99.9 regression in the fixed trace does not identify a cause inside the engine. Both deployed AOF implementations flush accumulated command records at beforeSleep before pending writes (Redis src/server.c:2100,2148; Valkey src/server.c:2066,2086). This is a different synchronization scheduling mechanism. No exact per-request barrier count or performance attribution was measured in this panel.

See SUMMARY.md for all separate seven-metric observations. wire-rounds.csv and wire-ratios.csv retain complete observed per-round data, favorable counts, ranges, and paired threshold flags. The latter flags need review, not a fully qualified production decision. See compact references.json and environment receipts for identity. Candidate, historical and competitor comparisons are scoped to this host and the given client. Clone ancestry and actual ELF hashes are fixed by the run plans. A difference could include compile layout, timing, or application/client differences. No cause has been assigned without a direct control.

