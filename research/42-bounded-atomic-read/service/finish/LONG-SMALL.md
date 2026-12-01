# Longer low-arity replication

Each depth-32 case contains 262,144 verified requests per process. The six ratios in each row give the rounds in execution order. Wall throughput includes client and server work.

| Backend | Request | CPU ns/op baseline / candidate | Paired CPU ratio | CPU ratios by round | kcmd/s baseline / candidate | Paired rate ratio |
|---|---|---:|---:|---|---:|---:|
| memory | get1 | 385 / 427 | 1.011 | 0.866, 1.512, 0.886, 1.167, 1.128, 0.894 | 1246.3 / 1170.8 | 0.937 |
| memory | exists1 | 463 / 438 | 0.915 | 0.865, 1.093, 0.812, 1.066, 0.893, 0.937 | 1152.8 / 1164.1 | 0.979 |
| memory | two | 526 / 508 | 0.939 | 0.993, 0.926, 1.014, 0.786, 0.835, 0.951 | 1064.5 / 1041.2 | 0.978 |
| memory | eight | 1041 / 954 | 0.949 | 1.061, 0.763, 0.895, 1.011, 0.912, 0.986 | 635.2 / 721.4 | 1.125 |
| sync | get1 | 456 / 432 | 0.957 | 1.014, 1.165, 1.104, 0.809, 0.900, 0.889 | 1074.0 / 1142.4 | 1.064 |
| sync | exists1 | 477 / 450 | 0.928 | 0.821, 1.254, 1.324, 0.732, 0.951, 0.905 | 1125.4 / 1138.7 | 0.990 |
| sync | two | 652 / 524 | 0.827 | 0.975, 1.128, 0.790, 0.817, 0.836, 0.617 | 923.2 / 1030.4 | 1.101 |
| sync | eight | 1168 / 907 | 0.838 | 1.080, 1.044, 0.688, 0.711, 0.961, 0.715 | 586.9 / 736.8 | 1.158 |
