# Recovery to first correct service response

This probe adds a process-boundary availability measurement to issue #51. A different process owns every fresh writer and reader. Both engines use their public, synchronous durability APIs. The parent observes the final acknowledgement, kills the writer with SIGKILL and waits for death before a common TTL deadline. It intentionally waits until the deadline passes. The elapsed interval from confirmed writer death to the first correct service response is reported, including this deliberate wait. Restart-only time begins immediately before spawning the replacement process.

The parent submits GET for a known live key through a pipe. The replacement first completes native open/replay. Kevy must report zero dropped bytes and no corruption. The replacement then loads every key in the defined write universe and verifies every value byte, its expected existence and its TTL class. It verifies absolute surviving deadlines against wall time to the millisecond (3 ms conversion tolerance), checks one never-written key, then dispatches GET. The parent independently constructs the expected 64 bytes and stops timing only after parsing and verifying the response. This external check prevents a partially restored engine or one easy key from qualifying as ready. The gate control supplies an internally valid image missing an unrelated cold key. Both engines must exit before sending a response.

| Measured field | Boundary |
|---|---|
| `outage_ns` | Confirmed writer death to first response verified by the parent |
| `intentional_ttl_wait_ns` | Confirmed death to start of spawning, including deliberate downtime to cross expiry |
| `spawn_to_verified_reply_ns` | Parent immediately before spawn to matching reply, including loader, scheduling, replay, validation, service dispatch and IPC |
| `open_ns` | Public native open/recovery including Kevy's replay health check |
| `oracle_ns` | Full known-domain value and deadline validation inside the reader |
| `first_get_ns` | First external service GET's embedded API time |
| `compact_ns` | Explicit writer-side checkpoint or synchronous rewrite elapsed immediately before ACK |
| `pre_bytes`, `bytes` | Sum of regular file lengths before and after optional consolidation. These are distinct from disk blocks allocated or bytes written |
| `process_cpu_to_reply_sample_ns`, `Rss_kib`, `Pss_kib`, `VmHWM_kib` | Replacement process CPU and memory sampled after the verified reply, before teardown. Parent CPU is excluded from this process metric |
 
## Workloads and boundaries

Every eighth key contributes to one of four classes. Five eighths have no expiry, one eighth expires while the process is dead, one eighth survives with an absolute deadline, and one eighth has a durable deletion. Changing writes use the first eighth of the keyspace. Each arm installs the same final values before the crash. The absolute deadlines use the same lifetime schedule in each independently generated fixture. The additional hot-write count and the consolidation method are explicit controls. Consolidation covers the still-live short-TTL cohort. The tables use paired repetitions and alternate engine order. CPU 6 is a fixed guest CPU on shared infrastructure. All image data uses ext4 on /dev/vdb and the page cache is warm. This is an acknowledged process-crash test. The reader checks the entire fixture universe. The run does not simulate storage loss, silent disk corruption, host reboot, cold disk cache or hostile wall-clock adjustment.

Nazo uses `DurableStore<[u8;8], Vec<u8>>`, 16 shards, and explicit `checkpoint()` in the compact arm. Kevy Embedded 7.0.0 uses 16 shards, `AppendFsync::Always`, manual TTL reaping and explicit `rewrite_aof()` in the compact arm. Both native opens perform their normal synchronous replay and their respective integrity checks. The Nazo TTL inspection in the verification gate uses public `update(... Change::Keep)`, which does not append a WAL record. Explicit maintenance time here measures one synchronous call without concurrent client traffic. It cannot establish a client-request pause in a live service.

Source inputs are af3f425c13d345e168eddb91dec60ee53baee237 (src tree 754bfe0a6207a7a16c17e6db1949bd57eb90d27f), the acceptance lock at that pin, and unmodified crates.io kevy-embedded 7.0.0 with core+persist, crate SHA-256 577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4. Rust 1.100.0, Edition 2024; compiler commit 0ef1bc386059596dada8fb65b50425aab2ea637a, LLVM 23.1.5. The built ELF SHA-256 is recorded in each raw JSONL header. Build paths can affect ELF identity.

## Running

Provide a Git checkout containing the fixed source revision and an empty build path. For an offline build prefetch the pinned Cargo dependencies and set CARGO_NET_OFFLINE=true. Choose an available guest CPU for replication and record it. Each JSONL output path must be new.

```bash
export CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=debuginfo
bash build.sh "$NAZO_REPO" "$RUN_DIR/build"
bin="$RUN_DIR/build/acceptance/target/release/u51-restart"
mkdir -p "$RUN_DIR/store"
taskset -c 6 python3 panel.py "$bin" "$RUN_DIR/store" "$RUN_DIR/results.jsonl" --keys 512 --history 32 --pairs 4
taskset -c 6 python3 panel.py "$bin" "$RUN_DIR/store" "$RUN_DIR/scale.jsonl" --keys 1024 --history 128 --pairs 2
taskset -c 6 python3 gate.py "$bin" "$RUN_DIR/store" "$RUN_DIR/gate.jsonl"
python3 summarize.py "$RUN_DIR/results.jsonl"
python3 summarize.py "$RUN_DIR/scale.jsonl"
```

The #74 four-key strong-sync experiment amortized opening, rewriting and reopening over its workload. Its C checkpoint is 14f3672d4fa3801ece69f734b618f4b769557e13. This probe measures the individual restart outcome with a complete fixture oracle. #71's network LOADING gate belongs to the Redis/Valkey TCP deployment and is a separate comparison. To reproduce in a second environment, keep the same public APIs and check the full oracle before collecting the first reply. Independent host replication and restart-tail quantiles are pending.
