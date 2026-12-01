# TCP service readiness after process kill

Both standalone releases used AOF, appendfsync always, disabled automatic rewrite and disabled scheduled RDB snapshots. Each image was created through acknowledged RESP commands before externally killing the server with SIGKILL. A fixed set of 1,024 keys has the same final values after one or sixteen write generations. The fixture includes a two-key MSET, 256 actively deleted keys, and another 256 whose deadline passed while the process was down. An independent in-memory expected-value map, outside the server process, controls all checks. The evaluator records the acknowledged command count and image file hashes. Three byte-identical copies of each killed image were opened in new processes. Hashing and copying warm the page cache.

From one monotonic timestamp immediately before spawning the server, the driver measured first TCP connection, successful PONG, checked GET/null for **all 1,538 keys**, checked exact DBSIZE 1,026, then made a new client connection for the first application's correct 64-byte GET. Time to ready includes the full application validation. An accepted connection or PONG is an intermediate milestone. The intentionally injected offline wait for the TTL fixture, image copying, and possible external deployment restarts were outside launch-to-ready timing. Each run is one standalone server and a separate client harness process, pinned to guest CPU 8 and 7 respectively.

| Deployment | Write generations | Acknowledged setup commands | Total image bytes | Connect median ms | PONG median ms | Full state median ms | First correct app reply median [min, max] ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| Redis 8.12.0 | 1 | 2,049 | 169,748 | 6.270 | 8.167 | 12.809 | 12.965 [11.120, 13.231] |
| Redis 8.12.0 | 16 | 17,409 | 1,673,738 | 7.536 | 21.271 | 24.687 | 24.850 [17.948, 27.583] |
| Valkey 9.2.1 | 1 | 2,049 | 169,734 | 4.994 | 6.954 | 10.211 | 10.317 [9.608, 10.866] |
| Valkey 9.2.1 | 16 | 17,409 | 1,673,724 | 12.459 | 36.529 | 77.569 | 77.754 [23.803, 154.160] |

All 12 launches completed the complete oracle; 18,456 terminal key checks plus 12 first-application GETs passed. Aggregate history length correlates with longer median restart in both tested conditions. The observed spread includes start scheduling, AOF replay and the Python audit. Three samples per image do not support P99 or a cross-deployment ranking. This covers process termination with hot filesystem pages; disk-cache cold startup and power-loss qualification remain open.

Run in this directory:

```sh
python3 resp_recovery.py "$REDIS_BIN" resp_recovery/redis.json
python3 resp_recovery.py "$VALKEY_BIN" resp_recovery/valkey.json
```

Each receipt contains version, binary SHA-256, image file digests and lengths, and all three runs' milestones and memory endpoints. Model inputs and generation order are fixed. Absolute deadline values change when rebuilding the fixtures. Full AOF images were held in temporary directories during each experiment.
