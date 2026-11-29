# C5 fixed native owner / coordinate discriminator

Predeclared before any retained C5 timing. Compare five monomorphic variants
within one new Rust1.100.0 optimized executable: Baseline, boxed H2, boxed H4,
arena H2, arena H4. Boxed code is the unchanged C4 engine; its numerical
results from a different executable/round are not causal controls here.

All useu64 native keys/values, deterministic DefaultHasher,16shards,CPU0, three
shuffled repetitions and10k warmup actions. Ordinary read versus prepared read
remain separate: prepared C5 caches a fully validated current-key arena index,
while boxed C4 caches directory coordinates. No claim attributes that entire
prepared-path change solely to allocation or locality. The baseline prepared
query caches its hash/shard. No generated payload or lookup work may vanish.

## Throughput:240 rows

Five modes ×eight paths ×two sizes ×three repeats. One million ordinary actions,
20,000 full sweep cycles per run. All checksums and final resident counts must
match. Sparse/stale are complete three-call cycles; churn isremove+insert.

```sh
python3 research/round5-integrated/hardware/arena_matrix.py \
 --output research/round5-integrated/hardware/results/c5-internal \
 --scratch /workspace/scratch/868b60a32ca6/evidence/c5-internal \
 --sizes 4096,65536 \
 --workloads read,miss,prepared,renew-extend,tx2,churn,sparse-expire,stale-expire \
 --kinds baseline,boxed-inline,boxed-side,arena-inline,arena-side \
 --ops 1000000 --sweep-ops 20000 --repetitions 3 --shards 16 --cpus 0 \
 --cargo-home /workspace/scratch/f24e11454917/toolchain/cargo
```

## Separate all-operation tails:60 rows

Five modes ×four paths ×65,536keys ×three repeats. Ordinary100k samples/run;
sparse cycles5k samples/run. P99.9 on those cycles remains null under the
unchanged sample gate. Do not pool runs or subtract timer overhead.

```sh
python3 research/round5-integrated/hardware/arena_matrix.py \
 --output research/round5-integrated/hardware/results/c5-internal-latency \
 --scratch /workspace/scratch/868b60a32ca6/evidence/c5-internal-latency \
 --sizes 65536 --workloads read,prepared,renew-extend,sparse-expire \
 --kinds baseline,boxed-inline,boxed-side,arena-inline,arena-side \
 --ops 100000 --sweep-ops 5000 --repetitions 3 --shards 16 --cpus 0 --latency \
 --cargo-home /workspace/scratch/f24e11454917/toolchain/cargo
```

## Boundaries

The runner binds both crates, baseline, manifests and actualELF. Preserve and
inspect the exact optimized path. Retain everyrun and adverse range. The fixed
stream measures a preallocated steady population after warmup; it does not
measure full construction latency, high-water memory after mass deletion or
large-inline-payload growth. Theorems charge those costs; do not manufacture
traffic or allocator statistics. The actual header/Slot census is separate.
No native bytes are cloned on read/renew; arena growth may move outer Records.
The boxed engine's stronger permanent resident-address property is not part of
the common baseline callback contract and remains an admitted extra feature.

After these300rows, run the separately fixed C5_EXTERNAL_PLAN.md60+60rows
serially. #35 remains blocked. Scope and complete-engine failures remain part
of the decision; these screens cannot certify global originality or universal
superiority over Baseline, Kevy or Valkey.
