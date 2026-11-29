# C3 Baseline shard controls: independent source review

Reviewer: `/root/lookup_controls`. I did not author the C3 runner/plan, Baseline,
native benchmark harness or external byte harness, and I am not the measurement
operator. I authored the Box/Arena strengthened lookup APIs and the separate
census harness. This review does not certify those authored components.

**No blocking source issue found for the declared exploratory scope.** I read
the final C3 runner/plan and their relevant inherited paths, and parsed Python
syntax without importing or executing any runner. I did not compile, time an
engine, rerun C2, or run a numerical replay during this review. Actual campaign
results and source/ELF arithmetic still require a separate post-campaign audit.

## Reviewed bytes

Paths are relative to the repository root.

| File | SHA-256 |
| --- | --- |
| `research/issue42-paid-location/hardware/baseline_shards_matrix.py` | `20dae965c5bb2dd66b61b0b0535f672d2e9743854f321fa266c976c922b2895e` |
| `research/issue42-paid-location/hardware/C3_BASELINE_SHARDS_PLAN.md` | `b687c3220b0f3395cadbe2f66c0c73b389bc4b235103c063c467c9356acabbf5` |
| `research/issue42-paid-location/hardware/native_matrix.py` | `1c7d352c7c8c8905ee79489c9940f3d963b1827ae35fadc496e1249cb1e0134c` |
| `research/issue42-paid-location/hardware/native/src/main.rs` | `368a003596fc3022cd9f45c1ed06d6fbdc1b1f8bf7761f06dd7bbe80e04fa8be` |
| `research/issue42-paid-location/hardware/external_matrix.py` | `19627240c3600b8c25ae39923838c791ecfe0b8b2e718dcfdd93310d977f45e3` |
| `research/issue42-paid-location/hardware/external/src/adapters.rs` | `051a2efc5345aba20d5b36d8baa6302ee5c72d61d69a2e29a1bb737beba456b2` |
| `src/store.rs` | `802e96bfd78dec73ecac30f5ab4984721fe6d3fad225a05a4766ab3f65a3dfd4` |
| `research/round5-integrated/hardware/run_observed.py` | `e826d69e8f6855b19c9ea391c0570915556bdece5417df39bb0e189c650d80a7` |

## Native configuration and complete cost

The matrix contains only Baseline at 64, 256 and 1,024 shards. Two sizes times
three shard counts times seven workloads times three repeats give 126 throughput
rows. One size gives 63 latency rows. Counts are fixed at 1,000,000 ordinary or
5,000 sparse-expiry operations for throughput, and 100,000 operations for every
tail workload. Each repeat is a separately shuffled complete configuration set.

The existing binary receives S as its shard argument, and its sparse action
passes that same S to `sweep`. Baseline caps the budget at its shard count and
visits every position; there is no retained 16-shard budget. Each timed sparse
action includes expiry update, full sweep, assertion of exactly one removal,
and reinsertion. Churn includes removal/reinsertion, and tx2 includes the full
guarded two-key transaction. Existing native checksum/final-state identities are
independent of S, so comparing those identities with C2 is semantically valid.

The plan's source model is accurate: Baseline already defaults to 256 shards,
selects a shard with bits starting at bit 32, stores its conservative deadline
bound alongside that shard's table, and scans only due tables after checking all
requested positions. More shards still pay more guards and separate allocation/
capacity overhead. The conditional uniform-hash model `2 - 1/S` for expected
distinct two-key shards is correct and explicitly not a proof about the actual
adjacent-key deterministic trace. It does not establish performance by itself.

## Native binding and failed observations

The runner has no build step. It requires the exact frozen native ELF hash,
both completed C2 manifests, their matching native source maps and raw JSONL
digests, and committed current source/plan. Every C3 process goes through the
existing serialized observation wrapper and must return matching before/after
ELF hashes, engine/workload/size/shards, mode and operation counts. Source hashes
are checked at campaign entry/completion; the C3 native wrapper invocation does
not independently rehash all sources inside every run. This matches the plan's
stated binding boundary and uses an unchanged compiled artifact throughout.

The trace signature checks include operation and warmup counts, warmup distinct
keys, checksum, final count/sum/digest, and exact-final-key verification. Latency
acceptance checks 100,000 samples, nonnegative integer quantiles and ordering;
throughput requires no per-operation sample vector. Compact rows retain the full
benchmark observation, CPU/memory endpoints, whole-process counters and binding
fields. A missing or invalid wrapper receipt becomes a failed row; process,
configuration and semantic failures are written and flushed before stopping.

## Existing-default byte extension

The plan adds only Baseline at 256 shards to the unchanged byte harness. One
engine times two worker counts times four workloads times two distributions
times three repeats gives 48 throughput rows and 48 tail rows. Explicit CLI
settings leave the other C2 defaults intact: 65,536 keys, 64-byte values, 20,000
warmups, 3,000,000 measured actions per worker (100,000 for tails), and the same
seed/distribution/bytewise-state contract. No 1,024-shard byte search or 16-shard
rerun is included. The native trace uses deterministic DefaultHasher; the byte
adapters retain their existing RandomState behavior across fresh processes.

The unchanged external runner still invokes its locked Rust release build and
records the resulting source/ELF identity. It does **not** itself enforce the
fixed C2 ELF hash or include the new C3 plan in its source map. The plan states
the additional operator acceptance conditions explicitly: preserve the fixed
external ELF, compare the full new/C2 source maps and record the committed C3
plan. These must be verified from the actual campaign manifests before treating
the append as a same-ELF control; this review does not claim a new automatic gate.

## Acceptance limits

All new configurations are appended later than C2. The three new native shard
counts are randomized together, but C2 Baseline-16/grouped controls and the
appended byte-256 run are not a new contemporaneous randomized comparison.
Neither source identity nor a matching trace removes cross-campaign hardware
interference. The plan correctly retains this qualification, all repetitions,
and regressions. Physical/PMU admission is still blocked.

Quantile sample counts, ordering and stored arithmetic can be checked from the
aggregates. Original per-operation duration vectors are not archived, so an
independent audit cannot reconstruct the individual nearest-rank P95/P99/P99.9
values. Report each repeat and its min/median/max, without pooling runs or
presenting closed-loop operation durations as open-loop service latency.
