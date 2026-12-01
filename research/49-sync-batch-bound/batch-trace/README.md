# Four-caller WAL batch diagnostic

This research patch instruments the existing af3f425 acceptance driver, the single-WAL coordinator and the real sync call. It captures only the measured changing-write phase. Every event carries the application worker ID installed in thread-local storage before the start barrier. Each worker reserves its own event vector. The main thread writes the CSV after the four workers have joined and the measurement has ended. An overflow fails the run. The clean-reopen and live payload oracles are checked by the summarizer.

## Collect on the target

Start in a clean clone of nazo-state. Set PROBE to the absolute directory containing these files, TARGET to a **fresh directory on the selected persistent mount**, OUTPUT to a fresh directory for receipts, and CPU_LIST to the CPUs assigned to this comparison. Keep Rust 1.100.0. The seed, key count, shard count, payload, warmup and timed interval below match the first #66 closed-throughput cell. Repeat with seeds 1123090433 and 1123090434 for a small paired panel.

```sh
git worktree add --detach "$OUTPUT/source" af3f425c13d345e168eddb91dec60ee53baee237
cd "$OUTPUT/source"
git apply --check "$PROBE/trace.patch"
git apply "$PROBE/trace.patch"
cargo +1.100.0 build --manifest-path acceptance/Cargo.toml --bin acceptance-closed --release --locked --target-dir "$OUTPUT/build"
NAZO_BATCH_TRACE="$OUTPUT/batches.csv" taskset -c "$CPU_LIST" "$OUTPUT/build/release/acceptance-closed" \
  --engine nazo --mode durable --workload changing_write --pass throughput --threads 4 \
  --shards 256 --keys 1024 --payload 4096 --pipeline 1 --seed 1123090432 \
  --seconds 5 --warmup 1 --directory "$TARGET" > "$OUTPUT/driver.json"
python3 "$PROBE/summarize.py" "$OUTPUT/batches.csv" "$OUTPUT/driver.json" > "$OUTPUT/summary.json"
```

The default capacity is 65,536 events per worker. Set NAZO_TRACE_EVENTS before launching if capacity is insufficient. Set a new trace/receipt path per run. Use the unpatched executable from the same commit, release profile, CPU set, mount and workload for a paired uninstrumented run. Conditional branches, clock reads, TLS and additional cache traffic perturb the diagnostic. Baseline performance and P99.9 need their own passes.

## Fields and checks

- E identifies the commit ticket, worker and pending depth just after enqueue under the state mutex. C records the leader, last ticket and number removed by that same exclusive queue cut. Sequential ticket IDs recover membership without shadowing the queue. E to C excludes time before enqueue, including shared-shard blocking.
- S and D bracket a successful call to File::sync_data after its frame writes. Their difference is the caller-observed service interval. Kernel return, descheduling and timestamp cost are all included. The physical device queue and its power-loss behavior require separate evidence.
- A records success just after the measured public adapter returns. The analyzer checks one outstanding call per worker, no repeated member within a batch, exact queue depths, event ordering, one successful sync per cut, complete ticket-to-ACK coverage and agreement with the driver operation count.
- The preceding batch's D to the next C measures the handoff gap. D to the next S also includes frame writes. Request age at a cut is measured per ticket and per batch's oldest ticket. Three-way counting preserves equal timestamps at boundaries. Reported percentiles are observed nearest ranks.
- In this caller-driven implementation, at most one worker can belong to both adjacent batches. If a previous member returns and re-enqueues after that synchronization, the first such admission before the next cut takes the available WAL and cuts the pending queue under the same mutex. Therefore a shared member must be the next leader. Four closed-loop, single-outstanding callers imply the sum of two adjacent batch sizes is at most five. The analyzer checks both identities for every measured pair, excluding the cross-warmup boundary. It checks all complete measured calls including the short final drain.
- The collected CSV stays at the target. The summary, driver oracles, precise build/source hashes, mount receipt, CPU set and matched uninstrumented results suffice for the shared checkpoint. Mixed loads, open arrivals, multiple stores and application-level batching require different checks.

## Guest calibration

guest-panel.py runs three short blocks of three arms under /tmp/nazo-state-round5-timing.lock. The arms are the original af3f425 acceptance-closed binary, the instrumented executable with tracing disabled, and the same executable with tracing enabled. Each arm occupies each position once across blocks. This balances run position across rounds. Engine memory layout, file allocation and guest scheduling can still vary. Pass the original and instrumented binaries with --baseline and --instrumented, the allowed CPUs with --cpus, fresh directories with --data and --raw, and a new JSON path with --receipt. The only workload is four durable synchronous changing-write callers, 1,024 keys and 4 KiB values. The driver checks all 1,024 full payloads live and on clean reopen. Each profile is a guest software measurement. The counterfactual effect of batch size on service time cannot be identified by grouping naturally occurring batches by size.
