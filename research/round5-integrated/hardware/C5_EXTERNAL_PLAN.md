# C5 fixed external byte screen

Status: declared before retained C5 execution. Run after complete arena semantic
validation, source publication, the C5 native matrix and its separate tail pass.
Do not change this selection based on attractive interim medians. All actual
sources and binaries must be bound again by each external matrix.

## Question, contract and controls

Compare monomorphic Baseline, boxed side-lazy, arena side-lazy, Kevy Embedded
and Valkey on the same ordinary borrowed-byte read and 50/50 read/owned-copy SET
stream. The requested result is the operation's visible byte state under a
guarded callback. Permanent addresses of outer native values are not part of
this comparison. Arena records can move while no callback holds a reference;
the arena contract and its independent address review must remain explicit.

The boxed and arena side modes retain the same 64-byte cell, 48-bit filter,
overflow handling and side-lazy expiry-gate family. Their ownership/storage
path differs. A different final executable can change layout even for unchanged
references; causal comparisons belong within the C5 build. C4 results remain
historical evidence and are not an absolute-time baseline for an arena speedup.

The new driver also supports arena-inline (H=2), while arena-side uses H=4.
The fixed external matrix selects arena-side only. Root's matched native matrix
compares both inline/side layouts, ordinary/prepared access and complete expiry
cycles. These immortal byte cases do not themselves exploit expiry-observation
suppression or prepared arena locators.

## Fixed budget

Each pass has five engines × two workloads × one/four workers × three
repetitions = **60 retained rows**. The two separate passes total 120 rows.
All cases use 4,096 exact 16-byte keys and 64-byte values. Native engines request
16 shards; Valkey uses the existing real server with one I/O thread and TCP
depth one. The same seed provides matching per-worker request prefixes.

Throughput uses 5,000,000 operations per worker for native engines, including
Kevy, and an explicit 200,000-operation prefix for Valkey. It has no per-operation
timers. The separate latency pass uses 100,000 operations per worker for every
engine, timing every operation. Both passes use 20,000 untimed warmup operations
per worker. Expected totals are 606 million measured throughput operations,
15 million measured latency operations and 6 million warmup operations.

The logical budget is CPU 0 for one worker and CPUs 0–3 for four workers.
The Valkey clients and server share that mask. Migration inside the mask is
allowed; no physical-core count or exclusive host reservation is implied.
Cases remain shuffled within repetitions, with all outcomes retained.

Each latency worker has 100,000 samples. A run's aggregate has 100,000 or 400,000
samples. P99.9 is descriptive, with only 100 observations beyond that rank per
worker. Preserve each run's and worker's quantiles and maxima. Do not pool
repetitions, subtract timer overhead, infer arrival-response tails or mix the
latency phase's elapsed throughput into the no-timer pass.

## Exact serial commands

Run from `/workspace/scratch/868b60a32ca6/nazo-state` only after the C5 source
checkpoint is committed and pushed. The runner rejects modified measured files
and nonempty output directories. First preserve and inspect the actual C5
internal executable, then build the external executable. Inspect its actual
optimized measured worker before accepting external evidence.

```sh
python3 research/round5-integrated/hardware/external_matrix.py \
  --output research/round5-integrated/hardware/results/c5-external-throughput \
  --scratch /workspace/scratch/868b60a32ca6/evidence/c5-external-throughput \
  --cpus 0,1,2,3 --threads 1,4 \
  --engines baseline,side-lazy,arena-side,kevy,valkey \
  --workloads read,mixed50 --keys 4096 --shards 16 --payload 64 \
  --repetitions 3 --ops 5000000 --valkey-ops 200000 \
  --warmup-ops 20000 --seed 20261129 \
  --cargo-home /workspace/scratch/f24e11454917/toolchain/cargo \
  --valkey /workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server
```

```sh
python3 research/round5-integrated/hardware/external_matrix.py \
  --output research/round5-integrated/hardware/results/c5-external-latency \
  --scratch /workspace/scratch/868b60a32ca6/evidence/c5-external-latency \
  --cpus 0,1,2,3 --threads 1,4 \
  --engines baseline,side-lazy,arena-side,kevy,valkey \
  --workloads read,mixed50 --keys 4096 --shards 16 --payload 64 \
  --repetitions 3 --ops 100000 --warmup-ops 20000 --latency \
  --seed 20261129 \
  --cargo-home /workspace/scratch/f24e11454917/toolchain/cargo \
  --valkey /workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server
```

```sh
python3 research/round5-integrated/hardware/summarize_external.py \
  research/round5-integrated/hardware/results/c5-external-throughput \
  research/round5-integrated/hardware/results/c5-external-latency \
  --output-prefix research/round5-integrated/hardware/results/c5-external-summary
```

## Resource and acceptance scope

Use explicit driver-known client/server phase CPU and RSS/PSS endpoints. Memory
is the per-run maximum of two simultaneous endpoint totals, not a continuous
peak or allocation census. Generic wrapper descendant discovery remains known
to omit the Valkey child and is excluded from total-memory claims. CPU keeps
its 10 ms process-counter resolution; short latency phases cannot support fine
CPU-efficiency comparisons. Never replace unavailable PMU events with software
CPU time or analytic estimates.

Require unchanged source and executable receipts, actual matching variants,
all worker completions, declared operation/sample counts, zero operation errors
and agreement of equal-prefix checksums. The planned 36 checksum accounting
groups contain 24 actual multi-engine comparisons: 12 native throughput groups
and 12 all-engine latency groups. The other 12 contain only the shorter Valkey
throughput prefix and provide no cross-engine checksum comparison. Correctness
smoke must precede source freeze, with timings discarded. Checksums are execution
checks, not full-state proofs. No arbitrary transaction, durable recovery, expiry or native owned-return
advantage over Kevy or Valkey follows from this byte screen. Valkey includes
transport and server work. #35 physical admission remains blocked.
