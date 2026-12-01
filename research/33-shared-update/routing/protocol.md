# #33 routed-counter control

Four pinned guest callers issue complete native one-key operations on an in-memory store with 256 shards. Each operation returns the new integer. The Nazo path is U’s public typed Store::update with Change::set; the official Kevy Embedded 7.0.0 path is Store::incr, manual TTL maintenance. No TTL key or I/O participates.

Every process preloads 64 little-endian eight-byte keys, 16 in each actual shard 0, 64, 128 and 192. Nazo uses the ordinary RandomState. The appended research-only observer reads the exact routing function and lock address during setup; timed operations use the unchanged production method. Within each condition we record all 16 active keys, verify their routes and validate all 16 final counts plus sums of produced integers. Nazo also records resident value addresses; Kevy enumerates all 256 physical shards and verifies membership. Numeric keys are selected independently for the two hashers and across Nazo processes; paired treatments within a process share one store, fixed seed and layout. Do not treat numbers of comparable operations as byte-for-byte equivalence of native encodings or comparisons as lock-only latency.

The six arms use 16 active counters each. “Four” chooses four keys in each of four physical shards. “One” chooses 16 keys in one physical shard; the target rotates across repeats. Each worker loops a precomputed 16-entry schedule. In virtual 4×4 coordinates (route, cell), for lane l and step j mod 16 the cases are:

| Layout | Virtual route | Cell | Physical interpretation on four routes |
|---|---:|---:|---|
| owned | l | j mod 4 | One caller per shard and per key |
| private | j mod 4 | l | All callers visit each shard; each counter retains one writer |
| shared | j mod 4 | floor(j/4) | Same per-lane shard schedule; all callers also access all sixteen keys |

In “one,” both virtual coordinates select cells within one physical shard. Between one/four arms the exact active key identities and table access locality differ. Between four-private and four-shared the set of active keys, per-key total, per-lane route sequence, table, count and operation stay fixed. Workers have no per-step barrier. A slower treatment has a different actual wall-clock interleaving. Neither logical owner changes nor physical route knowledge measures lock handoffs, HITM events or cache-line traffic directly. The exact-audit pass stores every answer, reconstructs each key’s ordered lane-ID trace, verifies the sequence 1…N and each caller's own return order, and counts adjacent returns from different lanes. Audit perturbation prohibits extrapolating its exact turnover to timing runs.

The plain pass has no per-call clock. The independent sample pass collects one random lane-local phase from each group of 16 and reports nearest-rank API P95/P99/P99.9. Whole-interval process CPU and maximum concurrent worker finish cover calls, per-lane return-sum checking, release and endpoint overhead; terminal validation occurs afterward. RSS/PSS from smaps_rollup are taken after worker warm-up, touching buffers and resetting the table, before go. These are whole-process steady-point observations, not isolated engine allocations or peak RSS. Sample/audit modes have additional instrumentation memory.

The optional open pass assigns a predetermined absolute arrival to every request (4*j+l)/aggregate_rate after the common epoch, replays all arrivals on four FIFO lanes without skipping, and samples API and scheduled-arrival-to-completion time separately. Busy pacing and clock checks contribute to open CPU, so use plain CPU for intrinsic comparisons. At saturation the end-to-end percentiles depend on the finite offered burst, here fixed at 4*n arrivals; rate is a workload parameter, and throughput is achieved completions divided by elapsed time including drain. Neither closed-loop API tails nor open responses eliminate virtualization or scheduling effects.

Build on separate disposable source from af3f425c13d345e168eddb91dec60ee53baee237, Rust 1.100.0 / Edition 2024. Both engines run from one executable per build; one engine instance lives in each process.

```sh
git worktree add --detach /tmp/route33-base af3f425c13d345e168eddb91dec60ee53baee237
./build.sh /tmp/route33-base
flock -x /tmp/nazo-state-round5-timing.lock taskset -c 0 python3 run.py /tmp/route33-base/acceptance/target/release/r33-routing raw
python3 summarize.py raw .
```

The command file records exact CLI, seed, position and variant for each completed process. A six-position Williams cycle balances treatment order. Where fewer than six rounds run, ordering is partially balanced. Engine execution order alternates by repeat. No special counter path, production synchronization change or main update is introduced.
The recorded run used the matching Rust 1.100.0 release compiler and U’s cached locked release dependencies to avoid rebuilding them under guest I/O pressure. build-cached.sh records the direct compiler/linker flags and rlib selection. It expects the baseline with observer and harness in $R33_BUILD_ROOT/base plus U’s copied release target in $R33_BUILD_ROOT/warmtarget. build.sh is the ordinary source rebuild. The observed Nazo per-key selection is intentionally randomized anew on each execution.

To recompute the published route metrics and 64-byte line receipts from the 44 process outputs:
```sh
mkdir -p /tmp/r33-routes-raw /tmp/r33-routes-summary
tar -xJf raw.tar.xz -C /tmp/r33-routes-raw
python3 summarize.py /tmp/r33-routes-raw /tmp/r33-routes-summary
python3 footprint.py /tmp/r33-routes-raw /tmp/r33-routes-summary/footprint.csv
```
