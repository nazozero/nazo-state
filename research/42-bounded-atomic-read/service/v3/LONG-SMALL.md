# Longer low-arity replication

Each depth-32 case contains 262,144 verified requests per process. The six ratios in each row give the rounds in execution order. Wall throughput includes client and server work.

| Backend | Request | CPU ns/op baseline / candidate | Paired CPU ratio | CPU ratios by round | kcmd/s baseline / candidate | Paired rate ratio |
|---|---|---:|---:|---|---:|---:|
| memory | get1 | 413 / 417 | 0.967 | 0.990, 0.945, 1.094, 1.036, 0.918, 0.871 | 1212.6 / 1216.7 | 1.015 |
| memory | exists1 | 420 / 418 | 0.976 | 0.999, 0.899, 1.010, 0.954, 1.176, 0.954 | 1195.9 / 1195.4 | 1.041 |
| memory | two | 593 / 629 | 1.115 | 1.085, 1.253, 0.955, 1.144, 1.152, 0.832 | 907.3 / 913.5 | 0.995 |
| memory | eight | 1063 / 1027 | 0.960 | 0.649, 0.936, 0.985, 1.097, 1.404, 0.859 | 632.3 / 639.7 | 0.941 |
| sync | get1 | 399 / 453 | 1.043 | 1.014, 1.058, 1.028, 0.944, 1.156, 1.402 | 1264.0 / 1199.5 | 0.939 |
| sync | exists1 | 440 / 459 | 1.059 | 1.060, 0.924, 0.843, 1.057, 1.143, 1.063 | 1180.8 / 1165.2 | 0.989 |
| sync | two | 584 / 602 | 1.060 | 1.211, 1.287, 1.024, 0.957, 0.766, 1.095 | 932.5 / 914.6 | 1.001 |
| sync | eight | 1071 / 938 | 0.878 | 0.749, 0.976, 0.971, 0.755, 0.786, 1.109 | 643.0 / 703.7 | 1.098 |
