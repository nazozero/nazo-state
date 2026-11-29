# C3: Baseline shard-count strong control

This is an appended configuration experiment, with no Rust or engine changes.
The actual C2 native ELF remains
`be914efa3aec810ff274908a0534b8a6360e209082222fa1c57e0d9527f67857`.
The native runner does not compile. Its source manifest extends `native_matrix.sources()`
with this plan and the new runner, requires committed inputs, checks that the
native sources still match both frozen C2 manifests, and checks the actual ELF
against both manifests and the fixed hash. Source and ELF are checked again at
completion; each process receipt supplies before/after actual-ELF hashes.

## Question and source-based model

Baseline already stores one conservative exact-Instant expiry lower bound per
shard, adjacent to the native Swiss table and its guard (`src/store.rs`).
Its public `with_capacity` constructor already defaults to 256 shards; C3
therefore includes an existing default configuration, not a new engine design.
Increasing the shard count changes the existing hash-route mask; ordinary
queries do not gain a second logical-group lookup or leaf-hash transformation.
Hash bits 32 onward select the shard, separate from the Swiss low bucket bits
and high seven fingerprint bits. Native record ownership and public semantics
are unchanged. Internal bucket relocation stays within its shard's expiry
evidence domain.

For one randomly selected due key followed by a **full** sweep, a useful first
cost model is `S * guard_cost + due_shard_capacity * scan_cost`, with expected
due-shard residents approximately `N / S` under a balanced hash distribution.
This is a hypothesis, not a calibrated hardware prediction. Every sweep visits
all `S` shard positions with a read guard, then takes a write guard for a due
shard; the lower bound avoids scanning non-due tables. More shards reduce the
due table, but pay more guard operations, aligned shard storage and independent
table allocation/capacity rounding. Historical capacity and hash imbalance
also affect real scan costs. The constructor's `ceil(N/S)` capacity request
does not guarantee identical realized capacity across configurations.

For uniformly distributed independent two-key hashes, expected distinct shards
are `2 - 1/S`; increasing S from 16 to 1024 changes this expectation from
1.9375 to 1.9990234375. Actual adjacent-key traces use the fixed hasher, not a
proof of independence. Larger transactions, contention, lock cache locality
and store footprint require their own accounting. No result is predicted from
the formula alone. Compared with grouped64 at 16 guards, high-shard Baseline
removes the extra group layer but substitutes more separately locked expiry
domains. This control tests whether that existing simpler design gives the
better complete-path tradeoff.

## Fixed new matrix

Only **Baseline with 64, 256 and 1024 shards** is newly measured. Baseline with
16 shards and the other C2 implementations are not rerun.

- Throughput: 4,096 and 65,536 keys; read, miss, live-TTL read, renewal,
  remove/insert, two-key transaction and expire/sweep/reinsert; three complete
  shuffled repeats: **126 rows**. Ordinary operations use 1,000,000 measured
  actions after 10,000 warmups. Sparse expiry uses 5,000 complete cycles after
  100 warmup cycles.
- Tails: 65,536 keys; the same seven workloads and three shard counts; three
  complete shuffled repeats: **63 rows**, each with **100,000 measured actions**,
  including sparse expiry. Every run qualifies for the declared P99.9 sample
  threshold. Nearest-rank closed-loop operation durations include timer cost;
  distributions from separate repeats are not pooled.

The existing harness receives the actual shard count as its final positional
argument. `sweep(input.shards)` therefore visits the full 64/256/1024 shard set
on every measured sparse-expiry cycle. A 16-shard sweep budget must not be used
to make a larger configuration appear cheaper or leave the selected key due.
Each cycle includes renewal to now, sweep, the assertion of exactly one removal,
and reinsertion; churn includes removal and reinsertion. The scalar Baseline
renewal remains a copy-through-update adapter, not a non-Clone renewal API.

## Verification and reporting

The binary's final check requires exact presence and value at every key. The
new runner checks returned configuration, operations, warmup/distinct-key
counts, action checksum, final count/sum/digest and tail admission. These semantic
signatures must match the fixed, independently audited C2 Baseline-16 traces for
the same phase, workload and key count; no C2 timings are regenerated. An
independent post-campaign audit remains necessary for aggregate arithmetic and
all new bindings. The runner archives every compact observation, including a
failing row before stopping; output directories must be new.

Report all three repeats and per-configuration min/median/max for elapsed cost,
throughput, process CPU, RSS/PSS endpoints and P95/P99/P99.9. Process-memory
endpoints include driver state; they are not allocator live-byte measurements.
Full process CPU and wait4 lifetime metrics remain separately labeled.

C3 is a later **same-ELF, different-shard-count** extension. Its comparison to
C2 Baseline-16 or grouped64 is exploratory and **not a contemporaneous complete
randomized comparison**: elapsed-time environment and interference may differ.
The new shard counts are randomized among themselves for each complete repeat.
Physical/PMU admission under #35 remains blocked. No exclusive-host, instruction,
cache-traffic, universal engine ranking or open-loop service-arrival claim follows.

Execution, after review and committing this plan/runner:

```sh
python3 research/issue42-paid-location/hardware/baseline_shards_matrix.py \
  --output research/issue42-paid-location/hardware/results/c3-baseline-shards-throughput \
  --scratch /tmp/nazo-c3-baseline-shards-throughput --cpus 0
python3 research/issue42-paid-location/hardware/baseline_shards_matrix.py \
  --output research/issue42-paid-location/hardware/results/c3-baseline-shards-latency \
  --scratch /tmp/nazo-c3-baseline-shards-latency --cpus 0 --latency
```

## Fixed byte-path check of the existing default

Also append **Baseline with 256 shards only** to the complete byte-path
campaign. This is the constructor's existing default, selected for that reason;
it is not a later search over whichever native shard count happens to win.
Do not add a 1024-shard byte campaign or rerun the 16-shard byte configurations.
The byte-path measurements use the unchanged C2 external ELF
`34da3b93748e4e245a610287ed2c660de4e537880b6bcf6be17e2f2f2d333d9b`.

Reuse `external_matrix.py --engines baseline --shards 256` with its other
defaults: 65,536 exact keys, 64-byte payloads, seed 20261129, 20,000 warmup
actions per worker, one/four workers, uniform and existing 90%-hot distributions
with 64 hot keys, and read/mixed50/write/live-TTL read. Each throughput run has
3,000,000 measured actions per worker. Three complete shuffled repeats give
**48 throughput rows**. The separate `--latency --ops 100000` pass gives
**48 tail rows**, with 100,000 action samples per worker and the same exact
trace/state validation contract. Only shard count changes.

No new byte runner or engine source is introduced. The existing runner invokes
its exact locked/offline release build command; source remains frozen and the
actual artifact must retain the fixed C2 external ELF hash above. Before
accepting either new byte campaign, compare its full source map and actual ELF
identity with C2 external, in addition to the runner's ordinary per-process and
completion bindings. Record this committed C3 plan with the appended campaign.
A mismatched artifact is not evidence for this fixed same-ELF control.

All byte-path CPU, throughput, RSS/PSS, quantiles, worker checksums and full
bytewise final-state observations retain the C2 accounting boundaries. The
native sparse-expiry benchmark still uses a complete `sweep(S)` at every tested
S; there is no reduced budget or deferred cleanup in exchange for this byte
control. As with the native extension, comparing the appended 256-shard byte
results to C2 is exploratory across campaigns, not a contemporaneous complete
randomized comparison. Preserve all three repeats and all regressions.

```sh
python3 research/issue42-paid-location/hardware/external_matrix.py \
  --engines baseline --shards 256 \
  --cargo-home /workspace/scratch/f24e11454917/toolchain/cargo \
  --output research/issue42-paid-location/hardware/results/c3-baseline-default-external-throughput \
  --scratch /tmp/nazo-c3-baseline-default-external-throughput
python3 research/issue42-paid-location/hardware/external_matrix.py \
  --engines baseline --shards 256 --latency --ops 100000 \
  --cargo-home /workspace/scratch/f24e11454917/toolchain/cargo \
  --output research/issue42-paid-location/hardware/results/c3-baseline-default-external-latency \
  --scratch /tmp/nazo-c3-baseline-default-external-latency
```
