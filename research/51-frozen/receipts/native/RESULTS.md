# U51 native results

Registered 540 independent processes. Verified 360 public fixed-work records and 180 dynamic/maintenance controls. Unrecorded 0. Validation/execution failures 0. All repeated IDs remain in the raw receipts.

Across both observers, the matched native panel completed 190,500,000 measured engine operations and 18,400,000 generator controls. The full-timing native panel retained 104,450,000 aggregate API wall observations. The supplemental full-timing snapshot fixtures retained 7,680,000 separate one-caller observations.

Native no-regression qualification is withheld. The paired medians breached at least one registered threshold against af3 in 5 of the 11 fixed-work cases. The individual workload, observer and role results below remain independently attributable. These cells do not establish general superiority over official Kevy or deployment-level performance for either wire service.

The two native references use distinct claims. Relative throughput above 1 favors the candidate. Relative CPU, resident memory and API tails below 1 favor the candidate. Ratios are within-repeat medians. Open the pair CSV for every repeat and all role-specific P95/P99/P99.9. Throughput and CPU in this table come from the capacity pass. The last two columns come from a separate full-timing pass and have their own CPU, throughput and role counts in the CSV.

| Workload | Capacity Mops/s | CPU ns/op | Throughput / af3 | CPU / af3 | Throughput / Kevy | CPU / Kevy | Aggregate P99.9 / af3 | Aggregate P99.9 / Kevy |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| get-8k | 16.124 | 61.89 | 0.995 | 1.005 | 1.032 | 0.969 | 1.154 | 1.151 |
| miss-8k | 32.140 | 30.96 | 0.980 | 1.025 | 1.343 | 0.749 | 0.742 | 0.664 |
| write-8k | 10.910 | 91.49 | 1.163 | 0.860 | 1.478 | 0.677 | 0.962 | 0.981 |
| mixed20 | 34.511 | 103.76 | 0.999 | 0.992 | 1.201 | 0.903 | 1.000 | 0.429 |
| mixed50 | 30.544 | 117.87 | 0.989 | 1.016 | 1.217 | 0.853 | 0.980 | 0.825 |
| tx2 | 18.082 | 191.75 | 0.985 | 1.059 | 105.409 | 0.026 | 3.978 | 0.007 |
| ttl | 12.309 | 80.94 | 0.969 | 1.031 | 1.215 | 0.822 | 0.902 | 0.804 |
| churn | 5.084 | 196.64 | 1.007 | 0.990 | 3.231 | 0.308 | 1.029 | 0.037 |
| shared-four-tx | 1.634 | 1119.53 | 0.894 | 1.105 | 8.872 | 0.163 | 0.750 | 0.265 |
| get-large | 17.471 | 226.96 | 0.842 | 1.216 | 0.903 | 1.162 | 1.135 | 1.000 |
| write-4k | 2.773 | 359.79 | 1.002 | 1.000 | 1.479 | 0.676 | 0.883 | 0.264 |

Review thresholds apply independently to each metric. Role and observer rows count separately. For each row below the numeric range covers the worst registered favorable and adverse ratios, using candidate divided by reference. All threshold crossings are in the pair CSV.

| Reference | Metric | Formal cell warnings | Compared cells | Worst median | Cell and observer | Five individual ratios at that cell |
|---|---|---:|---:|---:|---|---|
| af3 | ops_s | 4 | 22 | 0.842 | get-large throughput | 0.85 / 0.84 / 0.95 / 0.81 / 0.43 |
| af3 | cpu_ns_op | 4 | 22 | 1.216 | get-large throughput | 1.22 / 1.32 / 1.02 / 1.21 / 1.51 |
| af3 | peak_rss_kib | 0 | 22 | 1.006 | mixed50 latency | 1.00 / 1.00 / 1.01 / 1.01 / 1.01 |
| af3 | peak_pss_kib | 0 | 22 | 1.006 | mixed50 latency | 1.00 / 1.00 / 1.01 / 1.01 / 1.01 |
| af3 | aggregate_p95_ns | 0 | 11 | 1.091 | get-8k latency | 1.98 / 1.46 / 0.55 / 1.00 / 1.09 |
| af3 | aggregate_p99_ns | 0 | 11 | 1.095 | get-8k latency | 1.33 / 1.46 / 0.69 / 0.95 / 1.09 |
| af3 | aggregate_p999_ns | 3 | 11 | 3.978 | tx2 latency | 11.28 / 7.34 / 1.05 / 3.98 / 1.00 |
| af3 | read_p999_ns | 2 | 6 | 1.154 | get-8k latency | 1.15 / 1.50 / 0.71 / 1.00 / 4.52 |
| af3 | write_p999_ns | 1 | 7 | 3.978 | tx2 latency | 11.28 / 7.34 / 1.05 / 3.98 / 1.00 |
| kevy | ops_s | 3 | 22 | 0.903 | get-large throughput | 0.94 / 0.90 / 0.89 / 0.94 / 0.49 |
| kevy | cpu_ns_op | 2 | 22 | 1.162 | get-large throughput | 1.20 / 1.16 / 1.06 / 1.15 / 1.35 |
| kevy | peak_rss_kib | 0 | 22 | 0.976 | get-large throughput | 0.98 / 0.98 / 0.98 / 0.98 / 0.98 |
| kevy | peak_pss_kib | 0 | 22 | 0.976 | get-large throughput | 0.98 / 0.98 / 0.98 / 0.98 / 0.98 |
| kevy | aggregate_p95_ns | 0 | 11 | 1.085 | get-large latency | 1.23 / 0.93 / 1.08 / 0.95 / 1.09 |
| kevy | aggregate_p99_ns | 0 | 11 | 1.004 | get-8k latency | 1.27 / 1.34 / 0.92 / 0.95 / 1.00 |
| kevy | aggregate_p999_ns | 1 | 11 | 1.151 | get-8k latency | 1.15 / 1.23 / 0.91 / 0.95 / 4.20 |
| kevy | read_p999_ns | 1 | 6 | 1.151 | get-8k latency | 1.15 / 1.23 / 0.91 / 0.95 / 4.20 |
| kevy | write_p999_ns | 0 | 7 | 0.981 | write-8k latency | 0.98 / 1.04 / 0.78 / 0.73 / 1.12 |

| Runtime snapshot fixture, positions | CPU / earlier static | Throughput / earlier static | P99.9 / earlier static | CPU / same-build static |
|---|---:|---:|---:|---:|
| 1 | 0.418 | 2.392 | 0.700 | 0.430 |
| 2 | 0.483 | 2.085 | 1.053 | 0.475 |
| 8 | 0.942 | 1.062 | 0.840 | 0.946 |
| 8dup | 1.490 | 0.672 | 1.292 | 1.696 |
| 64 | 0.791 | 1.264 | 1.128 | 0.679 |

| First-sweep fixture | Arm | Independent processes | Median inspected records | Removed | Median first-sweep µs | Median second-sweep µs | Median PSS after shrink / after drop (KiB) |
|---|---|---:|---:|---:|---:|---:|---:|
| direct | candidate | 5 | 0 | 0 | 4.78 | 0.54 | 21,414 / 21,414 |
| direct | af3 | 5 | 0 | 0 | 4.61 | 0.51 | 21,352 / 21,356 |
| renew | candidate | 5 | 130,081 | 0 | 1,514.44 | 2.34 | 21,399 / 21,403 |
| renew | af3 | 5 | 130,015 | 0 | 6,491.59 | 2.16 | 21,361 / 21,364 |
| batch | candidate | 5 | 131,072 | 131,072 | 14,431.14 | 2.23 | 21,425 / 21,425 |
| batch | af3 | 5 | 131,072 | 131,072 | 22,916.28 | 2.32 | 21,385 / 21,385 |
