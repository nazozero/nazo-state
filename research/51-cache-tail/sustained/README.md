# Bounded generational workload on one continuously live engine instance

A single writer owns the offered schedule and serves as the application caller. Operation j in window c is due at run-start + c seconds + j/rate seconds, independent of completion. Every scheduled request is executed; past-due requests start as soon as the preceding work permits. Dates use one monotonic epoch across the complete run. Each engine process stays alive for all windows, including cleanup and refill.

* A permanent application map contains 4,096 keys. Approximately 80% of background selections use its first 64 keys, the remainder use the full map. Reads verify all 256 bytes; changing replacements record a new version in the caller's oracle. The map is modified continuously through all cycles.
* Each second, 1,024 new, uniquely named keys are inserted with one common deadline at 450 ms. The next 512 calls renew every second key to 750 ms. The 600 ms witness verifies an original-deadline miss and a renewed hit. The caller requires enough time on either side of these boundaries to make the observation unambiguous.
* At the 820 ms arrival the application asks for physical reclamation to the same 4,096-entry baseline. Nazo calls public `sweep(64)`. Kevy runs public manual `tick()` and drains the application-visible expiry events from all shards. Counts are checked after the native work. This is a workload with a declared service opportunity and memory budget, not an assertion about default scheduling. Sampling and scanning counts have engine-specific meanings.
* Immediately after reclamation, the oracle verifies all 1,024 expired keys are unreadable and all 4,096 live keys have their exact expected payload. The final oracle checks all live keys again. Time spent on maintenance, verification and bookkeeping remains on the timeline, so delayed requests inherit the actual queueing. A missed observation window is an inconclusive TTL witness and a failed schedule-qualification run. A wrong value inside a qualified window is a semantic failure. A stalled reclamation fails its physical bound. The runner stops and preserves completed windows for all three cases.
* Each window publishes RSS/PSS after reclamation, counts of API calls, logical and physical checks, maintenance start/end, full-oracle time, process CPU, and three HDR distributions. Memory samples measure resident pages at a common lifecycle boundary; live allocations during refill may exceed them.

## Timing and acceptance

`api_ns` brackets selected public operations, a read's validation callback and the caller's successful write-version assignment. `schedule_to_entry_ns` includes producer lateness, waiting, argument generation, earlier requests, maintenance and the oracle. `e2e_ns` covers scheduled arrival to completion of the application operation. Timings use one monotonic clock. The three distributions have one sample per offered request and report P95, P99, P99.9 and maximum. The raw rows are one-second aggregates with independent quantiles per boundary. The summary reports medians and extremes of window-level metrics. An aggregate per-run P99.9 cannot be reconstructed from per-window quantiles.

Maintenance duration includes physical resident counts, all native sweep/tick calls, and Kevy event draining. Full validation and probing have separate duration fields. Pacing, maintenance, validation, memory observation, allocation, destruction, locks and timing overhead all contribute to the process CPU metric. Engine-only CPU attribution requires a separate control. The completion row includes final verification and all requested arrivals. The acceptance script rejects incomplete/truncated runs, accounting mismatches, missing windows, faulty resource timing and end-of-window residue. Per-window resident cardinality is an exact projection of this fixture; RSS/PSS also includes unused allocator capacity, histogram storage, runtime and mapped pages.

The measured build pins Nazo af3f425c13d345e168eddb91dec60ee53baee237, official kevy-embedded 7.0.0 through the acceptance Cargo.lock at that pin, Rust 1.100.0 and Edition 2024. The workload uses public embedded memory interfaces, default safe hashing and 64 shards. Hardware counters, physical-core isolation, allocator-internal state and multithreaded scheduling are outside this run's evidence.

## Reproduction

Set an empty build path and choose a permitted guest CPU. Use the same CPU for each engine and run them sequentially. For the recorded panel `cycles=240` and `rate=24000`. A fresh output file per process preserves truncation and failure visibility. For eight continuous hours per engine set `cycles=28800` (691,200,000 requests per engine at the same rate). Both duration and schedule remain explicit; only completed rows contribute to evidence.

```bash
bash build.sh "$NAZO_REPO" "$RUN_DIR/build"
bin="$RUN_DIR/build/acceptance/target/release/u51-sustained"
taskset -c 6 python3 environment.py "$bin" > "$RUN_DIR/environment.json"
cycles=240
rate=24000
for engine in nazo kevy; do
  taskset -c 6 "$bin" "$engine" "$cycles" "$rate" > "$RUN_DIR/$engine.jsonl" || exit 1
done
python3 summarize.py "$RUN_DIR/nazo.jsonl" "$RUN_DIR/kevy.jsonl" > "$RUN_DIR/summary.json"
```

Each 1-second window contains 24,000 observations. Its P99.9 is descriptive (about 24 observations in the upper 0.1%) and falls below the 100,000-sample formal acceptance threshold. Use the published window P95/P99 for supported window estimates. A median or maximum of window P99.9 values does not reconstruct a full-process P99.9.
