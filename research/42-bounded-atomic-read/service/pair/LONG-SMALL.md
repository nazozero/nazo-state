# Longer low-arity replication

Each depth-32 case contains 262,144 verified requests per process. The six ratios in each row give the rounds in execution order. Wall throughput includes client and server work.

| Backend | Request | CPU ns/op baseline / candidate | Paired CPU ratio | CPU ratios by round | kcmd/s baseline / candidate | Paired rate ratio |
|---|---|---:|---:|---|---:|---:|
| memory | get1 | 403 / 459 | 1.063 | 0.673, 1.045, 1.009, 1.163, 1.234, 1.081 | 1203.0 / 1145.2 | 0.962 |
| memory | exists1 | 443 / 476 | 1.038 | 0.931, 1.190, 1.055, 1.020, 1.173, 0.871 | 1070.2 / 1061.2 | 1.029 |
| memory | two | 612 / 582 | 0.977 | 0.735, 0.924, 1.266, 1.156, 0.895, 1.030 | 924.1 / 958.0 | 1.010 |
| memory | eight | 1202 / 1106 | 0.921 | 0.944, 0.897, 1.022, 0.974, 0.789, 0.861 | 577.2 / 628.2 | 1.118 |
| sync | get1 | 496 / 425 | 0.849 | 0.994, 0.818, 1.096, 0.653, 0.784, 0.880 | 1088.7 / 1149.5 | 1.126 |
| sync | exists1 | 521 / 501 | 0.963 | 0.832, 1.047, 0.862, 0.950, 1.172, 0.975 | 982.0 / 1057.0 | 1.048 |
| sync | two | 707 / 579 | 0.893 | 0.799, 1.115, 0.683, 0.951, 0.834, 0.975 | 844.6 / 971.3 | 1.070 |
| sync | eight | 1286 / 1089 | 0.857 | 0.897, 0.835, 0.880, 0.752, 0.683, 0.975 | 519.1 / 648.2 | 1.224 |
