# C-next Sync diagnostics and receive ablation

All 74 preregistered rows completed with exact responses and identical plan/ELF identities. Normal timings and I/O instrumentation are separate. Closed-loop phase tracing begins at the attempted send, so an upstream client FIFO or the first overload event is unobserved.

## Real append/sync calls. 768 checked 4KiB replacements per process

| Callers | Arm | WAL/AOF writes each round | WAL/AOF syncs each round | Sync wall fraction range | Observed diagnostic ops/s median |
|---:|---|---:|---:|---:|---:|
| 1 | candidate | 1536/1536/1536 | 768/768/768 | 0.949–0.971 | 707.7 |
| 1 | redis | 768/768/768 | 768/768/768 | 0.938–0.966 | 693.5 |
| 1 | valkey | 768/768/768 | 768/768/768 | 0.953–0.966 | 705.6 |
| 4 | candidate | 1536/1536/1536 | 768/768/768 | 0.985–0.987 | 737.8 |
| 4 | redis | 394/385/384 | 394/385/384 | 0.980–0.981 | 1373.2 |
| 4 | valkey | 384/387/388 | 384/387/388 | 0.980–0.982 | 1441.3 |

Counters observe successful real calls on the open WAL/AOF fd. The synchronization wall measurement includes thread scheduling while inside the call. No group commit modification. Timing numbers in this table are diagnostic and do not replace the frozen uninstrumented performance panel.

## Pipeline32 batch stage trace

| Arm / repetition | Exactly matched batches /4096 | recv return→send entry P95 µs | Maximum RTT µs | Largest segment of that batch |
|---|---:|---:|---:|---|
| baseline / 0 | 4095 | 3.060 | 889.705 | send_to_client_reply_ns |
| candidate / 0 | 4095 | 3.250 | 233.568 | client_send_to_epoll_ready_ns |
| candidate / 1 | 4095 | 2.600 | 152.426 | send_to_client_reply_ns |
| baseline / 1 | 4095 | 2.730 | 153.475 | send_to_client_reply_ns |
| baseline / 2 | 4095 | 3.090 | 2074.261 | send_to_client_reply_ns |
| candidate / 2 | 4093 | 2.580 | 153.105 | send_to_client_reply_ns |

Among the top 12 matched batches per process, 48/72 largest measurable intervals were outside epoll-ready→server-send-complete. These intervals can include network effects or preemption. The trace does not provide engine-only latency or a scheduler join. The diagnostic 4096 batches/run do not qualify P99.9.

## Same-ELF no recurrent zero-fill ablation

| Work and observer | Arm | ops/s | Service / total CPU ns/op | Combined RSS/PSS KiB | P95/P99/P99.9 µs | Lifecycle total CPU ns/op |
|---|---|---:|---:|---:|---:|---:|
| 1×1B GET P32 throughput | zero | 3377915.9 | 212.667/392.187 | 21344/10757 | —/—/— | 405.260 |
| 1×1B GET P32 throughput | reuse | 3423846.8 | 210.657/385.882 | 21404/10745 | —/—/— | 417.798 |
| 1×1B GET P32 latency | zero | 3158855.4 | 213.600/401.584 | 26940/16385 | 10.848/16.568/29.307 | 406.800 |
| 1×1B GET P32 latency | reuse | 3326826.8 | 207.523/393.059 | 27100/16385 | 10.769/15.368/28.197 | 398.101 |
| 1×64B GET P1 throughput | zero | 139578.6 | 4380.971/10126.524 | 28712/18125 | —/—/— | 11199.081 |
| 1×64B GET P1 throughput | reuse | 135489.2 | 4373.034/10110.111 | 28636/18101 | —/—/— | 11184.821 |
| 4×64B GET P1 latency | zero | 91697.9 | 5554.803/30961.614 | 33188/22726 | 79.513/104.230/149.456 | 32296.341 |
| 4×64B GET P1 latency | reuse | 92895.8 | 5429.526/30743.193 | 33064/22610 | 78.412/102.620/144.956 | 32107.932 |
| 4×4096B GET P1 latency | zero | 86103.8 | 6236.653/32519.020 | 96760/86306 | 80.542/105.100/157.775 | 34461.065 |
| 4×4096B GET P1 latency | reuse | 87648.4 | 6166.720/32613.540 | 96608/86170 | 80.482/104.900/149.556 | 34550.141 |

| Work and observer | Throughput | Service CPU | Total CPU | P99.9 |
|---|---:|---:|---:|---:|
| 1×1B GET P32 throughput | 1.009 [0.949,1.275] 4/5 | 0.995 [0.952,1.020] 4/5 | 0.992 [0.936,1.048] 4/5 | — |
| 1×1B GET P32 latency | 1.038 [1.005,1.073] 5/5 | 0.959 [0.943,0.994] 5/5 | 0.972 [0.965,0.999] 5/5 | 0.872 [0.584,1.182] 4/5 |
| 1×64B GET P1 throughput | 0.974 [0.940,1.077] 1/5 | 1.013 [0.968,1.033] 2/5 | 1.014 [0.970,1.025] 2/5 | — |
| 4×64B GET P1 latency | 1.001 [0.978,1.027] 3/5 | 0.981 [0.941,0.998] 5/5 | 0.995 [0.965,1.002] 4/5 | 0.986 [0.950,1.048] 4/5 |
| 4×4096B GET P1 latency | 1.007 [0.998,1.066] 4/5 | 0.989 [0.969,0.998] 5/5 | 1.002 [0.989,1.007] 2/5 | 0.948 [0.152,1.037] 3/5 |

Ratios are reuse/zero. Wins use the good direction for each metric. Paired distributions in paired.json. Every latency comparison uses independent full-observer processes with >=100,000 batch or single-request samples and exact application reply validation. No P99.9 is assigned to untimed processes.
