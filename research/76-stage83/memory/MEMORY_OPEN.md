# Short Memory open-load control

One predeclared rate of 60,000 read requests/s, 2.5 s per process, 150,000 offered per arm and repetition, 8,192 resident keys, 64 B values, two TCP workers, five paired repetitions. The inherited fc14d56a service-load independently offers work into a capacity-8,192 channel per worker. One fixed set of guest CPU IDs covers services plus workers, producer and sampler. The server uses one CPU. Same loopback RESP2 and full value oracle for all arms.

The FIFO interval starts just before the producer's try_send and ends immediately after the worker receives the admitted job. TCP starts before socket send and ends after decoded/validated reply. End-to-end runs from scheduled due time through that final reply. End-to-end is qualified only for observed completed jobs; the plan reports refused and drained requests. No internal service-stage timestamp is inferred.

The CPU measurement includes busy-spin pacing and all client worker threads. The diagnostic does not have the formal acceptance tool's strict pre-epoch CPU snapshot receipt. Lifecycle CPU includes the launcher/sampler and reaped children. CPU, tail and queue measurements from this short equal-offered-load run do not extend to service capacity or application SLOs.

| Arm | Completed and drops, min/max | After cutoff drained min/max | Throughput ops/s | Total / server / client CPU μs/op | RSS/PSS MiB |
|---|---:|---:|---:|---:|---:|
| candidate | 150000–150000 / 0–0 | 0–0 | 60000.0 | 31.109 / 6.800 / 24.291 | 8.703 / 5.361 |
| legacy | 150000–150000 / 0–0 | 0–0 | 60000.0 | 31.246 / 6.800 / 24.446 | 8.824 / 5.498 |
| redis | 150000–150000 / 0–0 | 0–1 | 60000.0 | 31.987 / 7.867 / 24.277 | 14.285 / 10.191 |
| valkey | 150000–150000 / 0–0 | 0–1 | 60000.0 | 31.992 / 7.667 / 24.388 | 12.809 / 8.704 |

| Arm | Stage | P95 / P99 / P99.9 μs | Min samples |
|---|---|---:|---:|
| candidate | producer_lateness | 0.084 / 0.089 / 9.295 | 150000 |
| candidate | user_fifo | 2.241 / 16.031 / 5480.447 | 150000 |
| candidate | encode | 0.110 / 0.140 / 0.180 | 150000 |
| candidate | tcp_request_wall | 14.431 / 19.327 / 35.519 | 150000 |
| candidate | due_to_reply | 16.431 / 47.839 / 5513.215 | 150000 |
| legacy | producer_lateness | 0.085 / 0.099 / 11.415 | 150000 |
| legacy | user_fifo | 2.381 / 949.247 / 7737.343 | 150000 |
| legacy | encode | 0.110 / 0.140 / 0.171 | 150000 |
| legacy | tcp_request_wall | 14.407 / 19.167 / 39.103 | 150000 |
| legacy | due_to_reply | 17.023 / 974.847 / 7770.111 | 150000 |
| redis | producer_lateness | 0.084 / 0.090 / 12.335 | 150000 |
| redis | user_fifo | 1.880 / 2.699 / 274.687 | 150000 |
| redis | encode | 0.100 / 0.111 / 0.160 | 150000 |
| redis | tcp_request_wall | 15.143 / 20.031 / 40.415 | 150000 |
| redis | due_to_reply | 17.583 / 23.023 / 307.711 | 150000 |
| valkey | producer_lateness | 0.086 / 0.809 / 12.175 | 150000 |
| valkey | user_fifo | 2.241 / 10.335 / 7880.703 | 150000 |
| valkey | encode | 0.110 / 0.150 / 0.171 | 150000 |
| valkey | tcp_request_wall | 14.511 / 19.535 / 45.471 | 150000 |
| valkey | due_to_reply | 17.007 / 37.983 / 7913.471 | 150000 |

| Qualified equal-work candidate/reference | Ratios median [range] | Pairs |
|---|---:|---:|
| legacy, tcp_plus_generator_cpu_ns_op | 0.999 [0.987, 1.003] | 5 |
| legacy, user_fifo_p999 | 1.134 [0.004, 88.057] | 5 |
| legacy, tcp_request_wall_p999 | 1.062 [0.429, 1.360] | 5 |
| legacy, due_to_reply_p999 | 1.133 [0.005, 69.902] | 5 |
| redis, tcp_plus_generator_cpu_ns_op | 0.972 [0.950, 0.988] | 5 |
| redis, user_fifo_p999 | 7.294 [0.223, 108.260] | 5 |
| redis, tcp_request_wall_p999 | 0.892 [0.615, 0.973] | 5 |
| redis, due_to_reply_p999 | 7.110 [0.272, 68.369] | 5 |
| valkey, tcp_plus_generator_cpu_ns_op | 0.971 [0.967, 0.986] | 5 |
| valkey, user_fifo_p999 | 0.850 [0.006, 6.936] | 5 |
| valkey, tcp_request_wall_p999 | 0.648 [0.570, 0.861] | 5 |
| valkey, due_to_reply_p999 | 0.850 [0.008, 6.815] | 5 |
