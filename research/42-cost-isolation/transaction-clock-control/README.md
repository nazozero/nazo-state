# Ordinary transaction clock control

This separate experiment evaluates only the tiny lazy transaction snapshot candidate at `352140a095a9ea7e0bea85356b6a6bca3704480e` against af3f425. It does not overwrite or repeat the already measured P2/reader-reservation harness.

A and C compile complete, identical baseline Store source as two module definitions. B compiles the complete candidate Store source. No persistence feature, reader-reservation policy, or P2 fair release is introduced. The compiler may fold identical functions. Exact source commits and SHA-256 digests are fixed in `source-manifest.json`; `prepare.py` checks them before extracting files.

## Controlled inputs

All three stores in one PID clone the same real `RandomState`, receive the same insertion order, and must have equal complete actual shard/bucket/capacity layouts. Salts and full salted hashes are not printed. Ordinary keys are `[u8;16]`, native values `[u64;8]` (64B). Read, changing_write, mixed50 and tx2 all use normal public APIs, not prepared reads.

Persistent workers execute fixed operation counts. Caller key partitions are logically disjoint but span shared physical shards. Full final values and operation-return checksums are compared with an independent off-timer sequential simulation. Warmup, value reset, source/layout inspection, oracle work and JSON output remain outside each measurement interval. There is no per-operation timer or latency histogram. Read consumes the first and last word under the real borrow; writes change every payload generation; tx2 publishes +1/-1 counters.

Candidate TTL behavior is checked in its separately committed unit tests. This harness intentionally exercises the no-TTL ordinary workloads whose unconditional transaction clock was the proposed unnecessary work. It does not claim independent TTL validation.

## Explicit worker pinning

Optional `--pin-workers 0,1,2,3` on the binary pins each persistent worker to exactly one CPU with `pthread_setaffinity_np`, then verifies the actual kernel affinity mask. A separate ready barrier completes setup before any measured phase. An unavailable CPU causes an explicit failure, with no silent substitution. `worker_affinity` records contain requested and observed CPUs. Without this option, the original inherited process affinity applies.

The runner's optional `--pin-cpus 0,1,2,3` takes the first N CPUs for N callers: one caller on CPU 0; four callers on 0/1/2/3. This is guest CPU placement, **not physical exclusivity**, host scheduling control or absence of cgroup throttling. The coordinator is not pinned by this option and waits during worker operations. Whole-process CPU includes the phase barriers and coordinator's measurement calls.

## Fixed finite plan

Defaults in `run.py`: five independent PIDs per caller count (1 and 4), `2^21` operations per caller per measured phase, one four-slot A/B and one four-slot A/C comparison per workload per PID. That is 32 measured phases and 32 fixed warmups per PID, ten PIDs total. Caller-count process order alternates between replicates.

Each PID receives an explicit `--round-start` index. Even block indices use ABBA and odd ones BAAB; A/B versus A/C order and workload order also change with this index. Public request seed changes by replicate, while every A/B/C comparison within its PID uses identical requests. RandomState's secret seed is independent of that request seed and is never exposed. Separate PIDs are not claimed to have identical hash layouts.

Results preserve all planned phases; no additional favorable rounds, deletion of adverse phases or automatic retries. A/C is an observational control, not an adjustment subtracted from A/B. The geometric phase ratio is calculated within each four-slot block. Independent PID results remain separate in `summary.json`; no production acceptance or statistical zero-regression inference is made by this runner.

No RSS/PSS ranking is appropriate because three stores and all plans are resident simultaneously. There is no tail, durability or competitor ranking. Default-constructor and application-layout acceptance remain separate gates.

## Build and execute

From this directory:

```bash
python prepare.py
cargo +1.100.0 build --release --offline --locked
python run.py --out results/fixed-001 --threads 1,4 --processes 5 \
  --rounds 1 --ops 2097152 --warmup 4096 --pin-cpus 0,1,2,3
```

The runner writes `plan.json` before executing and refuses a nonempty result directory. `--plan-only` freezes the exact commands and ELF/input hashes without running them. `--candidate-repo` and `--baseline-repo` let `prepare.py` access the fixed commits in separate local repositories. Verified source copies are included, so building does not require historical binary archives.

Do not recursively format frozen source modules. Format the harness only with `rustfmt --edition 2024 --config skip_children=true src/main.rs`. Runtime qualification uses an explicitly smaller operation count and is retained separately; it is not evidence for the formal fixed plan.
