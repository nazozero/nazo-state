# Service Sync values as Postcard bytes

Study source starts at ce9613752e4dcde5eaca050302e612e53300a7e2. The service-only prototype uses a transparent SyncBytes(Vec<u8>) to call the existing Serde serialize_bytes method. Memory still stores Vec<u8> for keys and values. Sync keys remain Vec<u8>. No generic store API, type specialization, native payload, WAL framing, post-sync publication, ACK, or scheduling mechanism changes. Serde is a direct service dependency on a package and derive feature already in the locked graph.

Postcard 1.1 uses the same varint length for byte slices and Vec sequence encoding. Its serialize_bytes extends the destination from a contiguous slice. The old Vec Serialize implementation uses the sequence of u8 elements. We explicitly retain Vec Deserialize via Serde transparent derivation, and hence do not claim faster replay. This format equivalence is specific to the locked serializer in this study. The full byte-identical WAL control verifies actual command framing and hashing, beyond a bare serializer comparison.

## Evidence and scope

- 4 callers, 4KiB successful Sync replacements. Untimed client loop service CPU/op 0.948× [0.935,1.029], four pairs lower. Total CPU/op 0.974×. Throughput 0.987× [0.915,0.995], no winning pairs. The independent TCP latency pass yields service CPU/op 0.925× [0.880,0.986], five pairs lower. Total CPU/op 0.959×, throughput 1.010×, P99 0.916× [0.853,1.087]. Lifecycle total CPU 0.984×/0.971× in the two passes.
- 4 callers, 64B Sync. Service CPU/op 0.995× [0.957,1.082]. P99 0.819× spans 0.462–1.225×. The small-value control does not establish a stable gain. Each timed Sync run retains 1,536 samples and a null P99.9.
- Memory four-caller 64B read yields throughput 0.996×, service CPU/op 1.029× [0.996,1.043], total 1.002×, P99.9 0.998×. The replacement control yields throughput 1.001×, service CPU/op 0.991× and total 1.007×. Both Memory versions use Store<Vec<u8>, Vec<u8>>, but the original and dual-mode study are distinct ELFs. These check a possible collateral effect of service trait/layout changes; they do not qualify a final one-mode build.
- A separate counted control confirms exactly 768 successful real syncs, 1,536 WAL writes and identical total write bytes for 768 checked 4KiB writes in both Sync modes. Byte serialization removes CPU work. The per-command physical barrier remains.
- Frozen, study-Vec and study-Bytes produced complete identical 537,180-byte WALs covering empty data, 127/128 length crossing, binary keys, 4KiB and maximum 512KiB values, absolute TTL, GETEX PERSIST, integer increments and GETDEL. Both frozen→Bytes→frozen and Bytes→frozen→Bytes appended and reopened. All 30 measured Sync processes also reopened with the other study arm and verified all 1,024 keys.
- Both service unit and all four TCP tests and the two inherited real-fdatasync-success-then-reported-EIO controls passed. After EIO the first uncertain command could recover while the unattempted suffix stayed absent. This is process/contract evidence and not device failure certification.

This is a candidate for independent review of **large-value Sync CPU cost**. No stable throughput gain has been shown, and the command barrier remains the dominant limit in this environment. The dual-mode patch is a controlled research artifact. A build for adoption would drop the startup selector and Vec comparison monomorphization, then need its own source receipt and repeat checks. Host core exclusivity and hidden cgroup ancestors are unknown.

See SUMMARY.md for the seven metrics, separate client, server and total CPU, RSS/PSS and TCP observer scope. PLAN.json fixes setup, binaries, seed hashes and 50 interleaved processes. ratios in pairs.json retain all observed pairs. Compiler/cgroup/mount identity is in environment.txt. No executable or WAL is attached.

## Reproduction

Requires previously built frozen Stage 83 service and benchmark harness in the sibling path shown below. This is the same cnb-igu, Rust 1.100.0 and dedicated per-process timing lock as Stage 83. The build keeps frozen profile conditions. Neither production sources nor the original Stage 83 worktree are edited. Choose an empty worktree and place this report's scripts there.

~~~sh
A=/workspace/nazo-wire-bytes
BASE=/workspace/nazo-stage83-sync
mkdir -p "$A/data" "$A/attempts"
git -C "$BASE/repo" worktree add --detach "$A/source" ce9613752e4dcde5eaca050302e612e53300a7e2
cd "$A/source"
python3 tools/source_manifest.py check
python3 "$A/make-bytes.py"
rustfmt +1.100.0 --edition 2024 --config skip_children=true crates/nazo-state-server/src/{engine,main,engine_tests}.rs
git diff -- Cargo.lock crates/nazo-state-server > "$A/service-bytes-study.patch"
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --release --locked --offline -p nazo-state-server
cd "$A"
python3 wire-bytes.py prepare
python3 wire-bytes.py plan --plan PLAN.json
python3 wire-bytes.py run --plan PLAN.json --output rows.jsonl
python3 compat.py > compat.json
# Reuse c-next/wire-sync's compiled probe.so and source harness on the same guest.
python3 count-bytes.py > counts.json
python3 summarize.py > SUMMARY.md
cd "$A/source"
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 test --release --locked --offline -p nazo-state-server
flock /tmp/nazo-state-round5-timing.lock python3 docs/convergence/integration-evidence/verify_suffix.py target/release/nazo-state-server /workspace/nazo-next-sync/barrier.so /workspace/nazo-next-sync/static/research/75-service --core 253
~~~

vec and bytes use the same study ELF. The NAZO_WIRE_BYTES=legacy selector is checked once at startup and picks the typed legacy Sync instance. The fast type is otherwise used only in durable service mode. The network client and monitor are identical in every cell. Timing samples cover request send through complete response validation. There is no independent producer FIFO measurement.

