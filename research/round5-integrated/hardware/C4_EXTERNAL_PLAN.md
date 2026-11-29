# C4 fixed external byte screen

Status: command plan prepared before the retained external runs. Execute only
after the root's C4 native matrix and separate TTL-tail pass release the timing
slot. This plan changes no measured source. All six engines use the same frozen
C4 driver/source set; each matrix binds the actual source and executable again.

## Question and budget

Compare monomorphic Baseline, Packed, inline-lazy, side-lazy, Kevy Embedded and
Valkey on ordinary borrowed byte reads and a 50/50 read/owned-copy SET stream.
These mostly immortal entries test the ordinary cost of the gate representation.
They do not demonstrate deferred-expiry benefits; the native exact-TTL and
renewal-to-observation discriminators carry that question.

For each pass: six engines × two workloads × one/four workers × three
repetitions = **72 retained rows**, shuffled within repetitions. Keys are exact
16-byte keys; 4,096 resident keys, 64-byte values and 16 requested shards.

The logical budget is CPU 0 for one worker and CPUs 0,1,2,3 for four workers.
Workers can migrate within that mask. The Valkey server and its clients share
the same total allowed mask; there is no extra server CPU. This does not prove
four physical cores, topology, exclusive placement or PMU access.

Throughput has no per-operation clock. All native engines, including Kevy, use
5,000,000 operations per worker; Valkey uses an explicitly shorter 200,000-op
prefix, allowing all engines to remain interleaved. A separate latency pass uses
100,000 operations per worker for every engine and timestamps **every** operation.
Both passes use 20,000 separate warmup operations per worker and the same declared
seed. The inherited CLI sample interval is unused by this finite driver.

Latency preserves 100,000 samples per worker and 100,000 or 400,000 samples in
the within-run aggregate. Each worker's P99.9 therefore has only 100 observations
beyond that rank. Report it descriptively with each run's variation. Timer cost
is included, and there is no open-loop arrival model or cross-run sample pooling.
Latency-pass throughput is not combined with the no-timer throughput pass.

## Exact serial commands

Run from `/workspace/scratch/868b60a32ca6/nazo-state`. Existing nonempty outputs
are never overwritten. A failed or binding-changed run is retained and stops
the matrix. Inspect the actual optimized external loop before accepting timing
evidence; preserve the C4 internal executable/codegen before any later rebuild.

```sh
python3 research/round5-integrated/hardware/external_matrix.py \
  --output research/round5-integrated/hardware/results/c4-external-throughput \
  --scratch /workspace/scratch/868b60a32ca6/evidence/c4-external-throughput \
  --cpus 0,1,2,3 --threads 1,4 \
  --engines baseline,packed,inline-lazy,side-lazy,kevy,valkey \
  --workloads read,mixed50 --keys 4096 --shards 16 --payload 64 \
  --repetitions 3 --ops 5000000 --valkey-ops 200000 \
  --warmup-ops 20000 --seed 20261129 \
  --cargo-home /workspace/scratch/f24e11454917/toolchain/cargo \
  --valkey /workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server
```

```sh
python3 research/round5-integrated/hardware/external_matrix.py \
  --output research/round5-integrated/hardware/results/c4-external-latency \
  --scratch /workspace/scratch/868b60a32ca6/evidence/c4-external-latency \
  --cpus 0,1,2,3 --threads 1,4 \
  --engines baseline,packed,inline-lazy,side-lazy,kevy,valkey \
  --workloads read,mixed50 --keys 4096 --shards 16 --payload 64 \
  --repetitions 3 --ops 100000 --warmup-ops 20000 --latency \
  --seed 20261129 \
  --cargo-home /workspace/scratch/f24e11454917/toolchain/cargo \
  --valkey /workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server
```

```sh
python3 research/round5-integrated/hardware/summarize_external.py \
  research/round5-integrated/hardware/results/c4-external-throughput \
  research/round5-integrated/hardware/results/c4-external-latency \
  --output-prefix research/round5-integrated/hardware/results/c4-external-summary
```

## Resource and acceptance scope

Use the driver's explicitly known client/server endpoint CPU, RSS and PSS.
Memory is the maximum of two simultaneous endpoint totals for each run, not a
continuous peak. Wrapper descendant enumeration has already omitted known
server children and remains excluded from total-memory analysis.

CPU retains its actual 10 ms process-counter resolution. Longer native phases
reduce that quantization fraction but do not erase it. Mean CPU cores is a
process accounting ratio, not proof of physical occupancy. Do not rank close
CPU differences below the recorded resolution/window uncertainty. Software
CPU time never substitutes for hardware cycles, misses or coherence events.

Verify manifest/source/binary equality, actual reported variant and operation
count, all worker completions, errors and equal-prefix checksums. Keep every
slow run. All results remain exploratory because #35 physical admission is
blocked. Valkey includes TCP depth-one transport and server command processing;
its deployment cost cannot be presented as an isolated table-algorithm ratio.
No durable, arbitrary transaction or native owned-return superiority follows
from this byte screen.
