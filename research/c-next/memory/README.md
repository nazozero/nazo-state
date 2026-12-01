# C Memory Pipeline32 and actual FIFO

The Stage83 throughput reversal did not reproduce on the independent Linux WSL2 site. All closed experiments read 4 KiB values from 8,192 populated keys with four TCP callers at Pipeline32. They use one client ELF and fixed server ELFs from ce9613752e4dcde5eaca050302e612e53300a7e2 and fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746.

| Candidate / baseline | Throughput median [range] | All client + server CPU/op median |
|---|---:|---:|
| Stage83 time-limited, no batch timestamp | 0.687 [0.646,0.976] | 1.014 |
| Stage83 time-limited, full timing | 1.010 [0.645,1.304] | 0.973 |
| WSL2 same time limits, no batch timestamp | 1.006 [0.869,1.009] | 1.001 |
| WSL2 same time limits, full timing | 1.001 [0.982,1.007] | 1.002 |
| WSL2 fixed work, no batch timestamp | 1.011 [0.967,1.029] | 0.995 |
| WSL2 fixed work, two clocks only | 0.994 [0.980,1.018] | 1.008 |
| WSL2 fixed work, full batch histograms | 0.995 [0.994,1.002] | 1.002 |

Each main closed cell has five fresh process pairs. Fixed runs issue exactly 131,072 warm-up commands and 3,200,000 measured commands per process, with 25,000 measured batches per worker. Observer modes share one ELF and the same protocol, key sequence, connection count, reply fingerprint validation and final full-payload check of all 8,192 keys. The original time-bound modes use 1.25 and 2.25 seconds and compare different observed work counts. Their deadline checks run after each group of 64 batches per worker. Both modes validate the same payload fingerprints and eventual final values. In fixed full-timing runs, every P99.9 has 100,000 whole-batch observations. Candidate/legacy P99.9 is 0.908 [0.808,0.989]. No tail statistic is assigned to a mode that omitted it.

Stage83's low-throughput subgroup occurs in every tested server arm across the original 40 rows, including both pinned Redis/Valkey releases. In the five original untimed pairs it occurs in three candidate rows and zero baseline rows. The reported CPU occupancy algebraically equals throughput × CPU seconds/op. This helps identify the different realized process occupancy in those observations. It does not locate who failed to receive CPU, when it happened, or why. The surviving artifact does not contain a scheduler trace and cnb-hom currently rejects SSH before authentication.

A deliberately single-logical-CPU closed diagnostic, with unchanged four connections and exactly 1,024,000 measured commands, accelerated both server versions by about 1.53× compared with the five-CPU affinity. Combined CPU/op dropped to about 0.42× while achieved average CPU occupancy dropped to about 0.65×. This bounds interpretation of occupancy. A smaller occupancy measurement is not evidence of a one-core throttle. This experiment does not establish an optimum CPU topology for deployed traffic.

The frozen Nazo ordinary GET still takes the per-key get callback. RESP serializes the payload into a per-connection output Vec and retains pending bytes for backpressure. Both pinned references can retain a counted output payload only when eligible. At one configured I/O thread the copy-avoidance threshold is 16 KiB by default in both, outside this 4 KiB cell. Their receive paths read into allocated SDS spare capacity and change logical length only after success. No architecture change follows from the observer/queue experiments. The separate Sync work owns the spare-capacity service experiment. [Redis reply and input paths](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/networking.c#L1252) · [Redis thresholds](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/server.h#L199) · [Valkey reply and input paths](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/networking.c#L281) · [Valkey defaults](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/config.c#L3284)

Reported combined memory is peak sampled at the same observation across the two processes. Server and client fields are available separately. One-tick quantization applies to server CPU. WSL2 shares the physical host and uses guest CPU IDs, not exclusive physical cores. Results are published per site and earlier Stage83 rows remain unchanged.

[Closed measurements](fixed-results.csv) · [Closed medians](fixed-results-medians.csv) · [Closed paired ranges](fixed-results-ratios.csv) · [Preserved Stage83 rows](inherited-stage83-p32.csv) · [Reproducible commands](REPRODUCE.md)



## First observed queue accumulation in the separate open P32 experiment

The independent producer offered 20,000 batches/s for five seconds, with 32 GETs per batch, four workers, 4 KiB values and 8,192 populated keys. This is a rate of 640,000 commands/s. It was overloaded in the measured deployment even though the bounded 8,192-batch FIFOs per worker accepted all requests. All 20 runs completed exactly 100,000 batches and checked every reply and every final key. Trace runs completed 70,132–82,094 batches by cutoff and drained 17,906–29,868 more. Throughput includes measured drain. Every latency quantile uses a batch, not an individual command.

| Trace-off deployment median | Nazo candidate | Historical Nazo |
|---|---:|---:|
| Throughput including drain, GET/s | 520,165 | 521,995 |
| Client + server CPU/op including producer, µs | 4.490 | 4.476 |
| Sampled peak total RSS/PSS, MiB | 47.57 / 44.84 | 47.75 / 45.02 |
| User FIFO P99.9, ms | 1,163.919 | 1,141.899 |
| Scheduled-to-reply P99.9, ms | 1,164.968 | 1,142.948 |

The medians of the five paired ratios differ from ratios of the displayed medians. Candidate/legacy trace-off ratios are 1.0024 throughput, 1.0018 total CPU/op, 0.9891 FIFO P99.9, 1.0284 TCP/decoding/validation P99.9 and 0.9890 scheduled-to-reply P99.9. With tracing enabled, throughput ratio is 0.9877 and scheduled-to-reply P99.9 ratio is 1.0642. Within each arm the trace intervention raises median paired FIFO P99.9 about 10% (candidate) and 9% (legacy). Use trace-off rows for deployment costs and trace-on rows for observed order of events.

The first batch to exceed 500 µs of FIFO wait in every trace was sequence 4, 5 or 8, near startup. At every such enqueue, an earlier batch on the same worker was already between entering TCP send and finishing decoded/validated response. That active prior interval lasted 0.387–0.510 ms. This identifies an earlier measured interval across the startup queue buildup. It does not identify a paused server thread, an engine API stall, a socket wait or validation as the unique cause. The witnesses retain global sequence, worker, Linux TID, scheduled, enqueue, pop, send and completion times relative to the experiment epoch, plus adjacent same-worker requests. No event for a different workload is assigned this origin.

[Open run rows](open-rounds.csv) · [Open medians](open-medians.csv) · [Open paired ranges](open-ratios.csv) · [Audit](audit.json)


## Prior #51 Memory 120k/s, independently reconstructed

This evidence comes from d6b9bbf5584e5bbca06abb3ca29b075fea09e5ae and GitHub Actions artifact 15512855712. The original zip SHA-256 is b1e7e050cbab732b890120d487c89389d760f57d726966820131d616b900fe01. The frozen U verifier checked all 60 Memory records against the recorded HDR buckets, final-dataset oracle receipts and resource denominators. The 15 selected rows have three engines, five repeats, 64 B values, four callers, one command per job, 80/20 GET/SET and six seconds at 120,000/s. Every process offered and completed 720,000 requests with zero drops. Each Nazo or Redis process drained one after cutoff, and Valkey drained one except for a three-request drain in rep2.

| Read-role P99.9 scope | Nazo absolute median | Nazo / Redis, paired median [range] | Nazo / Valkey, paired median [range] |
|---|---:|---:|---:|
| Producer lateness | 0.008 ms | 1.052 [0.812,1.848] | 2.181 [0.950,3.082] |
| User FIFO | 1.338 ms | 1.191 [0.064,7.243] | 1.469 [0.739,10.425] |
| TCP send through decoded/verified reply | 0.037 ms | 0.847 [0.583,1.334] | 0.881 [0.786,1.111] |
| Scheduled arrival through reply | 1.369 ms | 1.191 [0.066,6.122] | 1.457 [0.742,10.199] |

The marginal FIFO tail is much larger than the marginal TCP tail, and its adverse paired ratios track the end-to-end results. The archive stores independent HDRs for each role and stage. It has no common request sequence connecting the tail entries, preserving the prehistory and first FIFO buildup, or joining an earlier pending request to the same worker's send and response. It also has no matched server reactor/API or OS-TID timing for these requests. The first origin of each bad 120k/s tail therefore remains unresolved. The WSL2 P32 trace tests a different workload and site's startup sequence.

[Original #51 record and scope](https://github.com/nazozero/nazo-state/blob/d6b9bbf5584e5bbca06abb3ca29b075fea09e5ae/research/51-frozen/open/RESULTS.zh_CN.md) · [Recomputed selected rows](u51-120k-recomputed.csv) · [Recomputed paired ratios](u51-120k-ratios.csv)
