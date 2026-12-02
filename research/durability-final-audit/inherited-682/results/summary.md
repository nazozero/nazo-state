# Fixed-work synchronous durability results

Throughput, CPU and memory come from the untimed pass. Latency comes from the timed pass.

## adopter.csv

| Workload | Engine | Rounds | ops/s | CPU µs/op | RSS MiB | PSS MiB | Write P95 ms | Write P99 ms | Write P99.9 ms | Reopen ms | File MiB | Allocated MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| ttl-4x4096 | Kevy AOF 7.0.0 | 3/3 | 1995 | 35.08 | 12.68 | 10.86 | 4.50 | 7.07 | – | 12.54 | 2.17 | 4.00 |
| ttl-4x4096 | Nazo four WAL V3 | 3/3 | 1765 | 41.39 | 9.59 | 7.72 | 4.07 | 7.02 | – | 15.93 | 10.41 | 10.43 |
| ttl-4x4096 | Nazo four command AOF | 3/3 | 1742 | 34.50 | 9.40 | 7.62 | 4.05 | 6.34 | – | 5.81 | 2.41 | 2.43 |

## exact-h86.csv

| Workload | Engine | Rounds | ops/s | CPU µs/op | RSS MiB | PSS MiB | Write P95 ms | Write P99 ms | Write P99.9 ms | Reopen ms | File MiB | Allocated MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| mixed-4x4096 | Kevy AOF 7.0.0 | 4/4 | 8141 | 12.46 | 13.50 | 11.66 | 3.88 | 5.70 | – | 11.36 | 2.85 | 4.80 |
| mixed-4x4096 | Nazo COW redb | 4/4 | 2604 | 24.36 | 17.25 | 15.40 | 13.74 | 18.19 | – | 6.05 | 4.25 | 4.10 |
| mixed-4x4096 | Nazo four WAL V3 | 4/4 | 8314 | 10.46 | 10.39 | 8.57 | 4.05 | 7.57 | – | 4.96 | 2.91 | 2.93 |
| mixed-4x4096 | Nazo four command AOF | 4/4 | 7272 | 10.13 | 10.44 | 8.56 | 4.17 | 6.62 | – | 5.06 | 2.91 | 2.93 |
| write-4x4096 | Kevy AOF 7.0.0 | 4/4 | 1931 | 54.70 | 14.36 | 12.51 | 4.53 | 6.59 | – | 12.36 | 6.09 | 8.00 |
| write-4x4096 | Nazo COW redb | 4/4 | 613 | 107.44 | 20.67 | 18.76 | 14.78 | 19.50 | – | 5.99 | 4.25 | 4.10 |
| write-4x4096 | Nazo four WAL V3 | 4/4 | 1707 | 43.83 | 11.44 | 9.57 | 3.73 | 5.87 | – | 8.66 | 6.24 | 6.25 |
| write-4x4096 | Nazo four command AOF | 4/4 | 1886 | 42.55 | 11.39 | 9.63 | 3.67 | 6.66 | – | 8.58 | 6.24 | 6.25 |

| Workload | Engine | Role | Samples/run | P95 µs | P99 µs | P99.9 µs |
|---|---|---|---:|---:|---:|---:|
| mixed-4x4096 | Kevy AOF 7.0.0 | read | 819 | 1.03 | 354.81 | – |
| mixed-4x4096 | Nazo COW redb | read | 819 | 1.23 | 3000.32 | – |
| mixed-4x4096 | Nazo four WAL V3 | read | 819 | 0.78 | 729.09 | – |
| mixed-4x4096 | Nazo four command AOF | read | 819 | 0.77 | 234.44 | – |

## exact-jnp.csv

| Workload | Engine | Rounds | ops/s | CPU µs/op | RSS MiB | PSS MiB | Write P95 ms | Write P99 ms | Write P99.9 ms | Reopen ms | File MiB | Allocated MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| ttl-4x4096 | Kevy AOF 7.0.0 | 4/4 | 2428 | 44.45 | 12.80 | 11.00 | 3.01 | 4.85 | – | 12.60 | 2.10 | 4.00 |
| ttl-4x4096 | Nazo COW redb | 4/4 | 738 | 88.17 | 15.26 | 13.40 | 8.97 | 65.73 | – | 7.64 | 4.25 | 4.10 |
| ttl-4x4096 | Nazo four WAL V3 | 4/4 | 2417 | 44.65 | 9.73 | 7.93 | 2.87 | 4.29 | – | 8.91 | 6.25 | 6.25 |
| ttl-4x4096 | Nazo four command AOF | 4/4 | 2337 | 35.80 | 9.67 | 7.84 | 2.72 | 4.17 | – | 5.36 | 2.24 | 2.25 |

## exact-nlc.csv

| Workload | Engine | Rounds | ops/s | CPU µs/op | RSS MiB | PSS MiB | Write P95 ms | Write P99 ms | Write P99.9 ms | Reopen ms | File MiB | Allocated MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| ttl-4x64 | Kevy AOF 7.0.0 | 4/4 | 2241 | 35.34 | 5.95 | 4.11 | 3.97 | 7.22 | – | 10.48 | 0.13 | 2.00 |
| ttl-4x64 | Nazo COW redb | 4/4 | 613 | 90.57 | 5.18 | 3.33 | 8.66 | 70.96 | – | 3.70 | 0.21 | 0.14 |
| ttl-4x64 | Nazo four WAL V3 | 4/4 | 2291 | 34.68 | 3.77 | 1.96 | 3.19 | 4.98 | – | 2.27 | 0.34 | 0.35 |
| ttl-4x64 | Nazo four command AOF | 4/4 | 2229 | 31.76 | 3.75 | 1.96 | 3.42 | 5.43 | – | 2.65 | 0.27 | 0.29 |

## grouped-h86.csv

| Workload | Engine | Rounds | ops/s | CPU µs/op | RSS MiB | PSS MiB | Write P95 ms | Write P99 ms | Write P99.9 ms | Reopen ms | File MiB | Allocated MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| write-4x4096 | Kevy AOF 7.0.0 | 4/4 | 1920 | 52.57 | 14.32 | 12.52 | 4.51 | 7.07 | – | 12.96 | 6.09 | 8.00 |
| write-4x4096 | Nazo COW redb | 4/4 | 506 | 111.96 | 20.68 | 18.82 | 18.55 | 25.53 | – | 6.28 | 4.25 | 4.10 |
| write-4x4096 | Nazo COW redb batched | 4/4 | 1108 | 69.45 | 21.21 | 19.38 | 8.17 | 10.27 | – | 8.34 | 4.25 | 4.13 |
| write-4x4096 | Nazo four command AOF | 4/4 | 1924 | 42.41 | 11.38 | 9.57 | 3.69 | 7.86 | – | 8.45 | 6.24 | 6.25 |

## grouped-jnp.csv

| Workload | Engine | Rounds | ops/s | CPU µs/op | RSS MiB | PSS MiB | Write P95 ms | Write P99 ms | Write P99.9 ms | Reopen ms | File MiB | Allocated MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| mixed-4x4096 | Kevy AOF 7.0.0 | 4/4 | 10277 | 15.94 | 13.35 | 11.60 | 3.09 | 4.90 | – | 12.16 | 2.85 | 4.80 |
| mixed-4x4096 | Nazo COW redb | 4/4 | 3014 | 45.30 | 17.33 | 15.48 | 9.49 | 11.65 | – | 6.96 | 4.25 | 4.10 |
| mixed-4x4096 | Nazo COW redb batched | 4/4 | 4624 | 27.51 | 17.21 | 15.40 | 6.67 | 9.16 | – | 10.02 | 4.25 | 4.13 |
| mixed-4x4096 | Nazo four command AOF | 4/4 | 10707 | 14.26 | 10.33 | 8.54 | 3.04 | 4.95 | – | 5.54 | 2.91 | 2.93 |
| ttl-4x4096 | Kevy AOF 7.0.0 | 4/4 | 2358 | 39.55 | 12.71 | 10.96 | 3.11 | 4.44 | – | 12.04 | 2.10 | 4.00 |
| ttl-4x4096 | Nazo COW redb | 4/4 | 692 | 98.43 | 15.24 | 13.35 | 13.57 | 78.51 | – | 8.28 | 4.25 | 4.10 |
| ttl-4x4096 | Nazo COW redb batched | 4/4 | 1638 | 53.30 | 15.26 | 13.38 | 4.36 | 7.31 | – | 9.08 | 4.25 | 4.12 |
| ttl-4x4096 | Nazo four command AOF | 4/4 | 2261 | 40.35 | 9.66 | 7.81 | 2.89 | 4.50 | – | 5.80 | 2.24 | 2.25 |

| Workload | Engine | Role | Samples/run | P95 µs | P99 µs | P99.9 µs |
|---|---|---|---:|---:|---:|---:|
| mixed-4x4096 | Kevy AOF 7.0.0 | read | 819 | 2.25 | 231.29 | – |
| mixed-4x4096 | Nazo COW redb | read | 819 | 1.68 | 1628.93 | – |
| mixed-4x4096 | Nazo COW redb batched | read | 819 | 1.91 | 47.62 | – |
| mixed-4x4096 | Nazo four command AOF | read | 819 | 1.70 | 545.66 | – |

## grouped-nlc.csv

| Workload | Engine | Rounds | ops/s | CPU µs/op | RSS MiB | PSS MiB | Write P95 ms | Write P99 ms | Write P99.9 ms | Reopen ms | File MiB | Allocated MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| ttl-4x64 | Kevy AOF 7.0.0 | 4/4 | 2227 | 35.34 | 5.89 | 4.11 | 3.22 | 4.72 | – | 10.49 | 0.13 | 2.00 |
| ttl-4x64 | Nazo COW redb | 4/4 | 736 | 78.00 | 5.22 | 3.37 | 5.81 | 105.74 | – | 2.72 | 0.21 | 0.14 |
| ttl-4x64 | Nazo COW redb batched | 4/4 | 1512 | 45.35 | 5.26 | 3.35 | 6.19 | 7.94 | – | 3.49 | 0.17 | 0.14 |
| ttl-4x64 | Nazo four command AOF | 4/4 | 2332 | 32.83 | 3.73 | 1.92 | 3.22 | 5.24 | – | 2.01 | 0.27 | 0.29 |

## initial-h86.csv

| Workload | Engine | Rounds | ops/s | CPU µs/op | RSS MiB | PSS MiB | Write P95 ms | Write P99 ms | Write P99.9 ms | Reopen ms | File MiB | Allocated MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| mixed-4x4096 | Kevy AOF 7.0.0 | 5/5 | 8394 | 11.49 | 13.31 | 11.43 | 3.25 | 5.50 | – | 10.63 | 2.85 | – |
| mixed-4x4096 | Nazo COW redb | 5/5 | 2323 | 24.94 | 17.30 | 15.45 | 12.28 | 18.12 | – | 6.14 | 4.25 | – |
| mixed-4x4096 | Nazo WAL | 5/5 | 6589 | 8.57 | 10.24 | 8.46 | 5.88 | 9.41 | – | 3.33 | 2.83 | – |
| mixed-4x4096 | Nazo command AOF | 5/5 | 5979 | 8.76 | 10.24 | 8.47 | 4.78 | 7.16 | – | 3.27 | 2.83 | – |
| mixed-4x4096 | Nazo four WAL V3 | 5/5 | 9920 | 9.81 | 10.34 | 8.54 | 3.82 | 9.11 | – | 5.36 | 2.91 | – |
| write-4x4096 | Kevy AOF 7.0.0 | 5/5 | 1813 | 54.91 | 14.36 | 12.52 | 4.46 | 7.23 | – | 12.00 | 6.09 | – |
| write-4x4096 | Nazo COW redb | 5/5 | 463 | 111.92 | 20.74 | 18.85 | 13.67 | 17.71 | – | 6.28 | 4.25 | – |
| write-4x4096 | Nazo WAL | 5/5 | 1144 | 39.72 | 11.45 | 9.60 | 6.20 | 9.91 | – | 6.41 | 6.06 | – |
| write-4x4096 | Nazo command AOF | 5/5 | 1208 | 38.86 | 11.37 | 9.61 | 5.72 | 9.57 | – | 6.04 | 6.06 | – |
| write-4x4096 | Nazo four WAL V3 | 5/5 | 1903 | 43.77 | 11.43 | 9.65 | 3.95 | 6.46 | – | 8.34 | 6.24 | – |
| write-4x64 | Kevy AOF 7.0.0 | 5/5 | 1972 | 36.09 | 5.86 | 4.10 | 4.46 | 7.20 | – | 9.79 | 0.18 | – |
| write-4x64 | Nazo COW redb | 5/5 | 505 | 80.35 | 5.51 | 3.61 | 16.49 | 122.62 | – | 2.45 | 0.12 | – |
| write-4x64 | Nazo WAL | 5/5 | 1640 | 26.71 | 3.71 | 1.87 | 4.09 | 6.89 | – | 1.27 | 0.15 | – |
| write-4x64 | Nazo command AOF | 5/5 | 1590 | 25.92 | 3.68 | 1.84 | 4.58 | 7.65 | – | 1.28 | 0.15 | – |
| write-4x64 | Nazo four WAL V3 | 5/5 | 1551 | 34.91 | 3.79 | 1.93 | 3.97 | 6.24 | – | 2.08 | 0.33 | – |

| Workload | Engine | Role | Samples/run | P95 µs | P99 µs | P99.9 µs |
|---|---|---|---:|---:|---:|---:|
| mixed-4x4096 | Kevy AOF 7.0.0 | read | 819 | 1.05 | 465.15 | – |
| mixed-4x4096 | Nazo COW redb | read | 819 | 1.03 | 2641.92 | – |
| mixed-4x4096 | Nazo WAL | read | 819 | 0.77 | 924.16 | – |
| mixed-4x4096 | Nazo command AOF | read | 819 | 0.86 | 985.09 | – |
| mixed-4x4096 | Nazo four WAL V3 | read | 819 | 0.85 | 503.81 | – |

## initial-jnp.csv

| Workload | Engine | Rounds | ops/s | CPU µs/op | RSS MiB | PSS MiB | Write P95 ms | Write P99 ms | Write P99.9 ms | Reopen ms | File MiB | Allocated MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| transaction-4x4096 | Nazo COW redb | 5/5 | 1150 | 83.99 | 20.47 | 18.61 | 11.17 | 17.74 | – | 5.48 | 4.25 | – |
| transaction-4x4096 | Nazo WAL | 5/5 | 2635 | 28.50 | 11.31 | 9.51 | 4.83 | 7.12 | – | 5.76 | 5.04 | – |
| transaction-4x4096 | Nazo command AOF | 5/5 | 2541 | 30.10 | 11.30 | 9.51 | 5.36 | 6.97 | – | 5.55 | 5.04 | – |
| transaction-4x4096 | Nazo four WAL V3 | 5/5 | 4329 | 28.67 | 11.39 | 9.54 | 3.35 | 4.58 | – | 7.59 | 5.16 | – |
| ttl-4x4096 | Kevy AOF 7.0.0 | 5/5 | 2230 | 39.53 | 12.71 | 10.84 | 2.84 | 4.05 | – | 13.71 | 2.10 | – |
| ttl-4x4096 | Nazo COW redb | 5/5 | 724 | 87.34 | 15.22 | 13.34 | 14.79 | 58.10 | – | 5.42 | 4.25 | – |
| ttl-4x4096 | Nazo WAL | 5/5 | 1368 | 45.82 | 9.74 | 7.92 | 5.65 | 8.38 | – | 7.40 | 6.07 | – |
| ttl-4x4096 | Nazo command AOF | 5/5 | 1407 | 30.73 | 9.52 | 7.81 | 4.34 | 8.11 | – | 3.50 | 2.07 | – |
| ttl-4x4096 | Nazo four WAL V3 | 5/5 | 2221 | 46.39 | 9.77 | 7.93 | 3.31 | 4.90 | – | 10.17 | 6.25 | – |
| write-4x4096 | Kevy AOF 7.0.0 | 5/5 | 2014 | 64.92 | 14.45 | 12.54 | 3.31 | 5.41 | – | 12.99 | 6.09 | – |
| write-4x4096 | Nazo COW redb | 5/5 | 582 | 160.58 | 20.70 | 18.94 | 11.32 | 18.66 | – | 6.30 | 4.24 | – |
| write-4x4096 | Nazo WAL | 5/5 | 1328 | 49.50 | 11.38 | 9.60 | 4.62 | 6.22 | – | 7.08 | 6.06 | – |
| write-4x4096 | Nazo command AOF | 5/5 | 1312 | 49.19 | 11.37 | 9.57 | 5.26 | 7.68 | – | 6.42 | 6.06 | – |
| write-4x4096 | Nazo four WAL V3 | 5/5 | 2225 | 51.38 | 11.36 | 9.57 | 3.38 | 5.66 | – | 9.70 | 6.24 | – |

| Workload | Engine | Role | Samples/run | P95 µs | P99 µs | P99.9 µs |
|---|---|---|---:|---:|---:|---:|
| transaction-4x4096 | Nazo COW redb | read | 512 | 2.14 | 4067.33 | – |
| transaction-4x4096 | Nazo COW redb | transaction | 256 | 11689.98 | 14360.58 | – |
| transaction-4x4096 | Nazo WAL | read | 512 | 1.70 | 1177.60 | – |
| transaction-4x4096 | Nazo WAL | transaction | 256 | 4964.35 | 6959.10 | – |
| transaction-4x4096 | Nazo command AOF | read | 512 | 1.76 | 1352.70 | – |
| transaction-4x4096 | Nazo command AOF | transaction | 256 | 5279.74 | 8171.52 | – |
| transaction-4x4096 | Nazo four WAL V3 | read | 512 | 1.78 | 1130.49 | – |
| transaction-4x4096 | Nazo four WAL V3 | transaction | 256 | 3612.67 | 5894.14 | – |

## initial-nlc.csv

| Workload | Engine | Rounds | ops/s | CPU µs/op | RSS MiB | PSS MiB | Write P95 ms | Write P99 ms | Write P99.9 ms | Reopen ms | File MiB | Allocated MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| ttl-4x64 | Kevy AOF 7.0.0 | 5/5 | 2190 | 34.34 | 6.01 | 4.16 | 3.16 | 5.60 | – | 10.23 | 0.13 | – |
| ttl-4x64 | Nazo COW redb | 5/5 | 827 | 78.93 | 5.14 | 3.37 | 6.32 | 88.74 | – | 1.94 | 0.20 | – |
| ttl-4x64 | Nazo WAL | 5/5 | 1547 | 28.29 | 3.68 | 1.90 | 4.33 | 6.32 | – | 0.96 | 0.16 | – |
| ttl-4x64 | Nazo command AOF | 5/5 | 1500 | 26.65 | 3.62 | 1.83 | 3.70 | 5.55 | – | 0.96 | 0.10 | – |
| ttl-4x64 | Nazo four WAL V3 | 5/5 | 2182 | 33.98 | 3.78 | 1.93 | 3.30 | 5.51 | – | 2.01 | 0.34 | – |
| write-1x4096 | Kevy AOF 7.0.0 | 5/5 | 618 | 62.30 | 13.36 | 11.51 | 2.75 | 4.59 | – | 11.48 | 3.05 | – |
| write-1x4096 | Nazo COW redb | 5/5 | 654 | 103.74 | 17.13 | 15.36 | 3.29 | 4.57 | – | 6.17 | 4.25 | – |
| write-1x4096 | Nazo WAL | 5/5 | 743 | 45.37 | 10.23 | 8.45 | 2.63 | 5.07 | – | 3.61 | 3.03 | – |
| write-1x4096 | Nazo command AOF | 5/5 | 603 | 48.96 | 10.27 | 8.46 | 2.81 | 4.73 | – | 3.88 | 3.03 | – |
| write-1x4096 | Nazo four WAL V3 | 5/5 | 722 | 48.67 | 10.29 | 8.48 | 2.59 | 4.92 | – | 5.09 | 3.12 | – |

## ttl-history.csv

| Workload | Engine | Rounds | ops/s | CPU µs/op | RSS MiB | PSS MiB | Write P95 ms | Write P99 ms | Write P99.9 ms | Reopen ms | File MiB | Allocated MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| ttl-4x4096 | Kevy AOF 7.0.0 | 3/3 | 1912 | 37.14 | 13.12 | 11.33 | 3.91 | 6.82 | – | 14.79 | 2.58 | 4.16 |
| ttl-4x4096 | Nazo four WAL V3 | 3/3 | 1938 | 38.87 | 9.80 | 8.02 | 4.09 | 6.96 | – | 40.21 | 35.41 | 35.43 |
| ttl-4x4096 | Nazo four command AOF | 3/3 | 2109 | 35.17 | 9.68 | 7.87 | 3.75 | 6.31 | – | 8.51 | 3.40 | 3.41 |
