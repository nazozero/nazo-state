# Repeated-key replication

Each depth-32 case contains 262,144 verified requests per process. The six ratios in each row give the rounds in execution order. Wall throughput includes client and server work.

| Backend | Request | CPU ns/op baseline / candidate | Paired CPU ratio | CPU ratios by round | kcmd/s baseline / candidate | Paired rate ratio |
|---|---|---:|---:|---|---:|---:|
| memory | same_x63 | 1424 / 1317 | 0.891 | 0.706, 1.289, 0.771, 0.965, 0.981, 0.817 | 483.9 / 526.3 | 1.160 |
| sync | same_x63 | 1546 / 1233 | 0.856 | 0.794, 0.806, 0.982, 0.789, 0.906, 0.913 | 472.9 / 524.3 | 1.098 |
