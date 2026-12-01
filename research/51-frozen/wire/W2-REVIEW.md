# Successful replacement and mixed-work service comparisons

Sixty primary services completed 5,068,800 checked commands. The candidate and direct fc14 comparison used 24 fresh processes; the separate candidate/Redis/Valkey comparison used 36. Every offered fixed-work command completed with a checked reply. The 32-key workset used 64-byte values. Each mixed window executes four reads per write. Six paired, unfiltered repetitions are available for every reported workload. For Memory the client waits for each pipeline of 32 replies; for Sync it checks every reply before sending the next request. The two modes have distinct completion contracts. All Sync stores used guest ext4.

| Reference | Mode | Work | Throughput | Service CPU/op | Client + service CPU/op | End service RSS/PSS |
|---|---|---|---:|---:|---:|---:|
| fc14d56a | memory | mixed20 | 1.073 | 0.951 | 0.936 | 0.936 / 0.885 |
| fc14d56a | memory | set | 1.097 | 0.966 | 0.960 | 0.936 / 0.885 |
| fc14d56a | sync | mixed20 | 1.087 | 0.986 | 0.980 | 0.918 / 0.861 |
| fc14d56a | sync | set | 1.008 | 0.953 | 0.947 | 0.889 / 0.819 |
| Redis 8.12.0 | memory | mixed20 | 1.626 | 0.476 | 0.624 | 0.185 / 0.115 |
| Redis 8.12.0 | memory | set | 1.579 | 0.473 | 0.636 | 0.186 / 0.116 |
| Redis 8.12.0 | sync | mixed20 | 1.028 | 0.827 | 0.887 | 0.184 / 0.115 |
| Redis 8.12.0 | sync | set | 1.130 | 0.699 | 0.752 | 0.194 / 0.126 |
| Valkey 9.2.1 | memory | mixed20 | 2.064 | 0.406 | 0.478 | 0.213 / 0.136 |
| Valkey 9.2.1 | memory | set | 1.876 | 0.380 | 0.536 | 0.214 / 0.137 |
| Valkey 9.2.1 | sync | mixed20 | 1.047 | 0.855 | 0.920 | 0.215 / 0.138 |
| Valkey 9.2.1 | sync | set | 1.070 | 0.785 | 0.823 | 0.225 / 0.150 |

Ratios are candidate/reference within each repetition, then summarized by median. JSON tables retain all six individual ratios, range, per-arm values, per-process memory and role denominators. See the raw lifecycle rows for generation, initialization, warmup, observation and teardown. The candidate data in the internal two-arm campaign and the external three-arm campaign have separate process identities. Per-process RSS high water uses VmHWM; PSS is sampled immediately before/after windows. No per-operation latency instrumentation was installed in this capacity pass.

The clean reopen in every Sync arm returned the 32 final full values. The alternating benchmark pattern returns keys to the original generation by the end of the case. A separate untimed control compared 64 distinct 64-byte payloads per service through ACK and immediate GET and verified all 32 replacements after clean reopen. Failing or missing data and guest/device attributes cannot be inferred from a clean restart or the reported CPU. Compare the separate ACK-crash and service arrival evidence to their actual supported contracts.

