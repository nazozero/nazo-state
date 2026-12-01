# Independent audit: adjacent-screen

**Recommendation: stop the frozen S4 adoption/search attempt.** The declared target has a throughput regression in one of three rounds and a process CPU/op regression in all three. Do not select favorable rounds or use clocked-tail runs to reverse this untimed-screen decision. This rejects the present admission-gate implementation as an adopted improvement; it does not reject parallel persistence or the independently reproduced isolated I/O benefit.

Reviewed 2026-12-01T02:01:46.836997+00:00. **105/105 original receipts, 27 adjacent blocks, 9 cases and 51 paired comparison cells pass independent reconstruction.** Verified 533,561 actual completed requests and 4,722 retained memory samples. No benchmark process was added.

## The comparator is the original baseline

| Variant | Engine | Measured ELF SHA256 |
|---|---|---|
| base | nazo | `4a3c61ab3820989186573d69e360faf9df7aa30b9bf266ea50eb7e1034ea05f1` |
| s3 | nazo_parallel | `d202c2bcef00b98c20b237a08490cb32dc465e499235499eeaebc4bf48af0f88` |
| s4 | nazo_parallel | `e7f8a3504d2293c982b312da805bcffc21b0478c2d9becf9007ae095a10a5285` |
| kevy | kevy | `4a3c61ab3820989186573d69e360faf9df7aa30b9bf266ea50eb7e1034ea05f1` |

`base` is the unchanged production-source revision `af3f425c13d345e168eddb91dec60ee53baee237`, not serial mode in the S3/S4 ELF. Official Kevy and `base` share that baseline ELF. All variants have identical harness main.rs/Cargo.toml/Cargo.lock, Rust 1.100.0 and recorded build flags; baseline omits the parallel harness feature. S3 and S4 differ in these recorded build inputs: `src/parallel_commit.rs`.

The runner binds by variant label, so the two `nazo_parallel` binaries remain distinct. Original receipt ELF identities and retained binaries match; raw stdout equals each rows.jsonl record; all commands match planned engine/case/seed/CPU allowlist. The exclusive attempt marker, archived sources and every adjacent rotation were checked. Three rounds across four variants are not a complete Latin positional balance. Guest process windows do not overlap; guest locking does not establish exclusive physical-host hardware.

## Primary target: changing_write, four callers, 4 KiB

| S4 / original baseline | Repetition 0 | Repetition 1 | Repetition 2 | Favorable rounds |
|---|---:|---:|---:|---:|
| Throughput (higher is better) | 1.176456 | 1.054297 | 0.915764 | 2/3 |
| Process CPU/op (lower is better) | 1.010320 | 1.182688 | 1.449898 | 0/3 |
| Worker CPU/op (lower is better) | 1.018547 | 1.179562 | 1.447422 | 0/3 |

The exact preregistered primary requirement was: throughput improves in every round, its paired median is at least 1.05, and process CPU/op paired median is at most 1.05. The three respective checks are **False, True, False**. Throughput median is 1.054297; CPU/op median is 1.182688. The adoption gate therefore fails. Lower CPU in every round was not required; the actual 5% median tolerance is applied here.

The CPU direction also appears in worker CPU, so it cannot be assigned solely to the parent memory sampler. The primary condition fails without needing a post-hoc threshold or latency result. The full original preregistration is preserved in the audit JSON.

## All nine cells: S4 / original baseline

Entries are median [minimum, maximum] of the three paired ratios, followed by the number of favorable rounds. They are not ratios of pooled totals or ratios of independent medians.

| Work | Callers | B | Throughput ratio | CPU/op ratio | Peak RSS ratio | Peak PSS ratio |
|---|---:|---:|---|---|---|---|
| changing_write | 4 | 4096 | 1.054 [0.916, 1.176]; 2/3 | 1.183 [1.010, 1.450]; 0/3 | 1.001 [1.001, 1.001]; 0/3 | 1.001 [1.001, 1.001]; 0/3 |
| mixed20 | 4 | 4096 | 0.986 [0.972, 1.217]; 1/3 | 1.273 [0.898, 1.496]; 1/3 | 0.994 [0.989, 0.998]; 3/3 | 0.994 [0.989, 0.998]; 3/3 |
| mixed_tx | 4 | 4096 | 1.268 [1.078, 1.321]; 3/3 | 1.029 [0.714, 1.068]; 1/3 | 0.997 [0.997, 0.998]; 3/3 | 0.997 [0.997, 0.998]; 3/3 |
| changing_write | 1 | 64 | 0.962 [0.885, 0.986]; 0/3 | 1.064 [0.808, 1.096]; 1/3 | 1.010 [1.008, 1.013]; 0/3 | 1.013 [1.011, 1.017]; 0/3 |
| changing_write | 1 | 4096 | 1.138 [0.888, 1.261]; 2/3 | 0.691 [0.636, 1.169]; 2/3 | 1.002 [1.002, 1.005]; 0/3 | 1.002 [1.002, 1.005]; 0/3 |
| changing_write | 2 | 64 | 0.794 [0.695, 1.459]; 1/3 | 1.266 [0.657, 1.430]; 1/3 | 1.013 [0.991, 1.040]; 1/3 | 1.017 [0.987, 1.055]; 1/3 |
| changing_write | 2 | 4096 | 0.889 [0.851, 0.942]; 0/3 | 1.214 [0.972, 1.452]; 1/3 | 1.001 [0.997, 1.002]; 1/3 | 1.002 [0.997, 1.002]; 1/3 |
| mixed20 | 2 | 64 | 0.994 [0.894, 1.701]; 1/3 | 1.113 [0.793, 1.166]; 1/3 | 1.013 [1.011, 1.013]; 0/3 | 1.018 [1.017, 1.018]; 0/3 |
| mixed20 | 2 | 4096 | 1.030 [0.869, 1.067]; 2/3 | 0.823 [0.721, 0.977]; 3/3 | 0.997 [0.994, 0.999]; 3/3 | 0.997 [0.993, 0.999]; 3/3 |

The guard check separately records whether **all three** original-baseline ratios cross throughput <0.95 or process CPU/op >1.05. Crossed guards: changing_write/2/4096: throughput=True, CPU=False. The qualified-tail >1.10 guard is not evaluated here. The primary failure already prevents adoption.

## S3 and the single S4 intervention

| Work | Callers | B | S3/base throughput | S3/base CPU/op | S4/S3 throughput | S4/S3 CPU/op |
|---|---:|---:|---|---|---|---|
| changing_write | 4 | 4096 | 0.921 [0.883, 1.013]; 1/3 | 1.177 [1.118, 1.283]; 0/3 | 1.194 [0.904, 1.277]; 2/3 | 0.922 [0.903, 1.231]; 2/3 |
| mixed20 | 4 | 4096 | 0.826 [0.760, 0.917]; 0/3 | 1.221 [1.166, 2.286]; 0/3 | 1.279 [1.194, 1.328]; 3/3 | 0.770 [0.654, 1.043]; 2/3 |
| mixed_tx | 4 | 4096 | 1.047 [0.794, 1.160]; 2/3 | 0.989 [0.766, 1.756]; 2/3 | 1.138 [1.030, 1.598]; 3/3 | 0.933 [0.586, 1.081]; 2/3 |
| changing_write | 1 | 64 | 0.922 [0.820, 0.927]; 0/3 | 1.156 [1.046, 1.607]; 0/3 | 1.064 [0.960, 1.174]; 2/3 | 0.920 [0.503, 1.048]; 2/3 |
| changing_write | 1 | 4096 | 0.984 [0.829, 1.133]; 1/3 | 1.025 [0.990, 1.299]; 1/3 | 1.113 [1.072, 1.157]; 3/3 | 0.698 [0.620, 0.899]; 3/3 |
| changing_write | 2 | 64 | 1.001 [0.888, 1.637]; 2/3 | 0.844 [0.539, 1.172]; 2/3 | 0.891 [0.694, 0.894]; 0/3 | 1.220 [1.218, 1.500]; 0/3 |
| changing_write | 2 | 4096 | 0.936 [0.821, 1.027]; 1/3 | 1.106 [0.958, 1.112]; 1/3 | 0.909 [0.866, 1.147]; 1/3 | 1.267 [0.874, 1.313]; 1/3 |
| mixed20 | 2 | 64 | 1.044 [0.753, 2.021]; 2/3 | 1.341 [0.697, 1.498]; 1/3 | 0.953 [0.841, 1.188]; 1/3 | 0.830 [0.778, 1.138]; 2/3 |
| mixed20 | 2 | 4096 | 0.986 [0.979, 1.243]; 1/3 | 1.102 [0.719, 1.451]; 1/3 | 0.881 [0.859, 1.053]; 1/3 | 0.747 [0.673, 1.004]; 2/3 |

The two-caller write/mixed20, 64 B/4 KiB cells are explicit admission-wait guards. With one active lane and one queued singleton, the S4 second lane remains idle until admission becomes possible. Having no timer does not remove that wait. Interpret these cells as the measured cost of the frozen gate, without deleting unfavorable or noisy rounds.

## Official Kevy controls

| Work | Callers | B | S4/Kevy throughput | S4/Kevy CPU/op | Base/Kevy throughput | Base/Kevy CPU/op |
|---|---:|---:|---|---|---|---|
| changing_write | 4 | 4096 | 1.039 [0.903, 1.082]; 2/3 | 0.953 [0.845, 0.986]; 3/3 | 0.986 [0.920, 0.986]; 0/3 | 0.806 [0.680, 0.836]; 3/3 |
| mixed20 | 4 | 4096 | 0.951 [0.947, 0.956]; 0/3 | 1.030 [0.899, 1.180]; 1/3 | 0.960 [0.785, 0.978]; 0/3 | 0.809 [0.789, 1.001]; 2/3 |
| changing_write | 1 | 64 | 1.144 [0.844, 1.204]; 2/3 | 0.758 [0.699, 1.400]; 2/3 | 1.221 [0.878, 1.293]; 2/3 | 0.712 [0.637, 1.733]; 2/3 |
| changing_write | 1 | 4096 | 1.013 [0.923, 1.152]; 2/3 | 0.907 [0.748, 1.115]; 2/3 | 0.914 [0.811, 1.141]; 1/3 | 1.082 [0.776, 1.754]; 1/3 |
| changing_write | 2 | 64 | 0.688 [0.661, 1.071]; 1/3 | 1.179 [0.873, 1.555]; 1/3 | 0.833 [0.734, 0.990]; 0/3 | 1.087 [0.931, 1.329]; 1/3 |
| changing_write | 2 | 4096 | 0.951 [0.862, 1.183]; 1/3 | 0.792 [0.756, 1.182]; 2/3 | 1.070 [1.012, 1.255]; 3/3 | 0.777 [0.652, 0.814]; 3/3 |
| mixed20 | 2 | 64 | 1.012 [0.790, 1.236]; 2/3 | 0.982 [0.749, 1.421]; 2/3 | 0.795 [0.595, 1.382]; 1/3 | 0.945 [0.882, 1.219]; 2/3 |
| mixed20 | 2 | 4096 | 0.931 [0.790, 1.069]; 1/3 | 1.067 [0.479, 1.314]; 1/3 | 1.038 [0.740, 1.072]; 2/3 | 1.093 [0.582, 1.822]; 1/3 |

Kevy mixed_tx is deliberately absent: this experiment does not assert equivalent durable cross-shard crash atomicity. No fabricated Kevy transaction number is included.

## Actual work, weights, resources and remaining scope

| Primary-target variant | Actual operations, repetitions 0/1/2 | Process CPU/op µs, repetitions 0/1/2 | Maximum/minimum caller operations, repetitions 0/1/2 |
|---|---|---|---|
| base | 8896, 8453, 8755 | 60.683, 45.720, 55.018 | 1.34100, 1.12100, 1.20050 |
| s3 | 8288, 8604, 8376 | 67.871, 58.638, 64.782 | 1.06850, 1.23850, 1.10450 |
| s4 | 8092, 8051, 8102 | 61.309, 54.073, 79.771 | 1.02250, 1.01850, 1.02150 |
| kevy | 8028, 8066, 8053 | 72.546, 56.718, 80.904 | 1.00800, 1.01350, 1.01600 |

Every caller reaches its fixed 2,000-request common prefix and continues real work until the common stop. All extra requests and final in-flight drain are retained. Across all processes the largest caller max/min operation ratio is 1.93400; the largest final-drain fraction is 0.489%. Unequal caller contributions are recorded, not silently reweighted.

Process and worker CPU/op use actual completed requests as the denominator and are recorded in ns/op. Throughput uses the last-completion service window. RSS/PSS are KiB; peak is the maximum of retained samples during the CPU window, with before and endpoint values preserved separately. Sampling can miss shorter peaks. The JSON retains all 51 comparisons, including peak/endpoint RSS/PSS and each process’s worker counts.

This is a short closed-loop screen: three rotated adjacent blocks per case, guest CPU IDs, per-process RandomState sharding and no separate timed steady-state warmup. The common seed does not force identical shard collisions. These limits argue against a universal speed claim or CPU attribution; they do not justify ignoring the predeclared failed screen.

**No P95/P99/P99.9 population exists in this throughput pass.** The separately frozen, qualified latency study may describe the gate’s tail behavior, two-caller admission waiting and reader propagation. Its clocked throughput cannot rescue the failed uninstrumented adoption gate. Do not add threshold searches or favorable-run retries. Keep serial as default and retain S3/S4 as research evidence.

Evidence: `results/adjacent-screen/independent-audit.json` contains the independent per-process reconstruction, all source/ELF receipts, paired factors, worker weights, resource endpoints, preregistered plan and stop recommendation. The upstream isolated four-file/same-file parallel I/O benefit remains separate valid evidence for continued architectural research.
