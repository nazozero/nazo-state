# screen-v2 independent review

- 96/96 original receipts, plan identities, full-value/reopen oracles, actual counts, CPU arithmetic and RSS/PSS samples validated; 504,882 requests, 3,966 raw memory samples.
- Recomputed pair summaries match pairs.json exactly. This is throughput-only: no P95/P99/P99.9 observations are present; none are inferred.
- Measured ELF: `e5f1aa0db631394e4779b298484730e7995a30f05fe54b1224b44a03a4c8c7a6`. Current production/harness source mismatches against build receipt: [].
- Serial control and parallel candidate are modes in the same candidate ELF. This alone does not establish parity against the exact unmodified af3f425 executable.

| Work | Callers | Bytes | Parallel/serial throughput median [min,max], wins | CPU/op median [min,max], wins | Parallel/Kevy throughput, CPU/op median |
|---|---:|---:|---|---|---|
| changing_write | 1 | 64 | 1.0568 [0.9084,1.2396], 2/3 | 0.7378 [0.6863,1.5219], 2/3 | 0.8675, 1.1830 |
| changing_write | 1 | 4096 | 1.0695 [0.8597,1.2795], 2/3 | 1.1145 [0.7593,1.2457], 1/3 | 0.8747, 1.0606 |
| changing_write | 4 | 64 | 0.9395 [0.7872,1.0369], 1/3 | 1.0824 [0.9068,1.2086], 1/3 | 0.8138, 1.1785 |
| changing_write | 4 | 4096 | 0.9987 [0.8953,1.1416], 1/3 | 1.0828 [0.9905,1.3871], 1/3 | 1.1559, 0.7222 |
| mixed20 | 1 | 64 | 1.2015 [0.9359,1.2910], 2/3 | 0.9005 [0.7508,1.1963], 2/3 | 1.1565, 0.8067 |
| mixed20 | 1 | 4096 | 1.0429 [0.8579,1.1491], 2/3 | 0.9403 [0.5700,1.0713], 2/3 | 1.2437, 0.8235 |
| mixed20 | 4 | 64 | 0.9978 [0.8355,1.1808], 1/3 | 0.9178 [0.8187,1.3172], 2/3 | 0.8733, 0.9896 |
| mixed20 | 4 | 4096 | 0.9347 [0.8127,0.9423], 0/3 | 1.4644 [1.3585,1.6080], 0/3 | 0.9810, 0.9571 |
| mixed_tx | 1 | 64 | 0.9223 [0.8765,1.0094], 1/3 | 1.2170 [0.9767,1.2332], 1/3 | not equivalent |
| mixed_tx | 1 | 4096 | 0.9662 [0.6937,1.0918], 1/3 | 1.2143 [0.7939,2.5349], 1/3 | not equivalent |
| mixed_tx | 4 | 64 | 1.0003 [0.7296,1.0460], 2/3 | 1.0679 [0.9280,2.0362], 1/3 | not equivalent |
| mixed_tx | 4 | 4096 | 1.1089 [0.9666,1.1494], 2/3 | 1.0289 [0.9807,1.2889], 1/3 | not equivalent |

## Adoption and focused next evidence

- No cell has a parallel throughput win in all three rounds. The clearest repeated counterexample is four-caller 4 KiB mixed20: throughput 0.9347x (0/3 favorable), process CPU/op 1.4644x and worker CPU/op 1.4596x (both 0/3 favorable). This excludes the resource sampler alone as an explanation; it does not identify which coordinator or syscall work caused the extra worker CPU.
- The primary four-caller 4 KiB write target is essentially unchanged in median throughput (0.9987x) and costs 1.0828x CPU/op. Thus this screen does not justify production adoption. It also does not refute parallel persistence as a direction.
- Peak RSS/PSS ratios stay near one (small absolute changes); memory is not a demonstrated limiting cost in this screen.
- The immediate useful causal evidence is the already planned same-ELF q/L/O and batch diagnostic for direct writes. If it confirms batching loss or extra synchronization, inspect that mechanism before any broader tail matrix. A mixed20-specific diagnostic is justified only if the direct-write evidence cannot explain the repeated mixed20 CPU regression.
- These are three short repetitions with preload but no separate steady warmup and process-specific RandomState routing. Retain all round directions and actual caller weights; qualified tails and exact-af3f425 regression checks remain separate gates.
