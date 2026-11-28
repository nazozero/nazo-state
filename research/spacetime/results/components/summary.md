# Component measurements

Source commit: `beb66218b8b0ede5d3619b82b5ab6bbf7d27964a`. All 490 retained trials are in `trials.csv`.

Units below are ns per timed API operation (median, with minimum–maximum across trials).
A sweep-only row measures a complete sweep; `renew_min_sweep` averages a mixed renewal/sweep sequence.
`renew_extend_lifecycle` includes renewal and both final cleanup calls. These rows are not interchangeable.

Tree/flat is the same-layout comparison. Heap also changes placement and indirection.
These sequential volatile component timings do not establish a full-engine concurrency or durability gain.

## n=65,536; cells=4,096; concentrated

| Scenario | Flat ns/op [range] | Tree ns/op [range] | Flat / tree | Heap ns/op [range] |
| --- | ---: | ---: | ---: | ---: |
| one_due_sweep | 225,594.00 [194,503.00–4,289,106.00] | 284,936.00 [181,136.00–4,354,801.00] | 0.792× | 4,020.00 [1,488.00–4,700.00] |
| sparse_sweep | 254,035.00 [204,859.00–281,597.00] | 187,767.00 [174,464.00–220,144.00] | 1.353× | 10,912.00 [9,497.00–15,066.00] |
| renew_min_sweep | 220,847.09 [218,474.34–260,473.22] | 92,418.62 [81,271.31–230,346.62] | 2.390× | 76.81 [72.72–81.81] |

Ratios above 1 mean the tree took less time for this specific measured sequence; they are not overall scores.

## n=262,144; cells=256; uniform

| Scenario | Flat ns/op [range] | Tree ns/op [range] | Flat / tree | Heap ns/op [range] |
| --- | ---: | ---: | ---: | ---: |
| read_no_ttl | 71.78 [64.68–134.44] | 72.18 [66.68–98.27] | 0.995× | 86.31 [65.85–174.08] |
| read_ttl | 80.46 [70.74–85.14] | 78.77 [73.07–122.41] | 1.021× | 88.44 [87.13–175.84] |
| renew_extend | 88.47 [65.66–158.61] | 86.91 [79.05–173.22] | 1.018× | 468.07 [392.10–695.93] |
| renew_shorten | 88.00 [82.47–150.96] | 240.72 [209.32–296.74] | 0.366× | 1,232.66 [998.55–1,349.87] |
| renew_extend_lifecycle | 102.94 [89.42–205.09] | 97.87 [95.35–192.10] | 1.052× | 749.35 [736.27–874.37] |
| one_due_sweep | 5,355.00 [4,361.00–14,661.00] | 4,523.00 [3,653.00–6,916.00] | 1.184× | 1,957.00 [1,305.00–2,589.00] |
| sparse_sweep | 891,174.00 [532,974.00–4,884,803.00] | 587,803.00 [560,167.00–785,690.00] | 1.516× | 58,170.00 [54,619.00–4,143,355.00] |
| dense_sweep | 6,601,133.00 [2,639,136.00–7,087,135.00] | 2,696,671.00 [2,583,023.00–14,806,788.00] | 2.448× | 351,739,439.00 [314,732,103.00–360,372,819.00] |
| no_due_sweep | 497.59 [345.88–4,330.10] | 11.73 [11.30–12.00] | 42.429× | 13.46 [11.27–13.73] |
| renew_min_sweep | 7,368.68 [6,420.44–7,580.04] | 7,429.32 [6,260.27–12,539.26] | 0.992× | 82.13 [75.44–1,064.09] |

Ratios above 1 mean the tree took less time for this specific measured sequence; they are not overall scores.

## n=262,144; cells=4,096; uniform

| Scenario | Flat ns/op [range] | Tree ns/op [range] | Flat / tree | Heap ns/op [range] |
| --- | ---: | ---: | ---: | ---: |
| read_no_ttl | 79.95 [74.14–95.79] | 79.10 [72.07–91.70] | 1.011× | 85.90 [69.59–120.78] |
| read_ttl | 81.74 [78.37–87.00] | 81.91 [75.03–85.67] | 0.998× | 89.32 [73.55–96.15] |
| renew_extend | 94.67 [85.83–94.97] | 99.36 [91.54–195.13] | 0.953× | 399.59 [374.10–774.85] |
| renew_shorten | 97.47 [95.23–174.44] | 416.44 [343.57–768.24] | 0.234× | 1,255.40 [994.07–1,413.19] |
| renew_extend_lifecycle | 103.65 [94.93–109.73] | 111.91 [96.47–200.77] | 0.926× | 722.25 [669.37–759.01] |
| one_due_sweep | 6,711.00 [5,300.00–6,861.00] | 2,262.00 [2,212.00–2,367.00] | 2.967× | 1,744.00 [1,415.00–2,092.00] |
| sparse_sweep | 94,440.00 [81,638.00–169,647.00] | 88,701.00 [85,307.00–201,397.00] | 1.065× | 67,710.00 [58,659.00–68,887.00] |
| dense_sweep | 6,883,893.00 [2,913,685.00–8,163,156.00] | 6,716,421.00 [2,899,601.00–12,375,344.00] | 1.025× | 366,459,286.00 [320,537,035.00–445,517,491.00] |
| no_due_sweep | 13,659.39 [7,973.04–16,397.55] | 11.88 [11.01–32.26] | 1149.509× | 13.13 [12.79–15.95] |
| renew_min_sweep | 614.46 [517.64–617.21] | 630.08 [609.22–686.61] | 0.975× | 253.67 [167.79–359.90] |

Ratios above 1 mean the tree took less time for this specific measured sequence; they are not overall scores.

## n=1,048,576; cells=4,096; uniform

| Scenario | Flat ns/op [range] | Tree ns/op [range] | Flat / tree | Heap ns/op [range] |
| --- | ---: | ---: | ---: | ---: |
| one_due_sweep | 8,649.00 [7,618.00–11,701.00] | 3,537.00 [3,480.00–11,635.00] | 2.445× | 2,396.00 [2,060.00–3,029.00] |
| sparse_sweep | 1,402,322.00 [1,295,355.00–5,533,566.00] | 1,646,321.00 [1,473,006.00–5,377,793.00] | 0.852× | 420,081.00 [357,122.00–4,742,725.00] |
| renew_min_sweep | 2,173.41 [2,067.20–2,308.37] | 2,189.52 [2,019.39–5,401.18] | 0.993× | 255.99 [249.76–341.98] |

Ratios above 1 mean the tree took less time for this specific measured sequence; they are not overall scores.

## Counter interpretation

`examined` counts resident records passed to filtering, or expired heap roots removed; it omits empty buckets and heap repair reads.
`summary_reads` counts eligibility probes; `summary_writes` counts logical auxiliary-slot changes, not CPU loads/stores or cache lines.
`cell_visits` follows each engine's documented definition. RSS is the whole process including the harness, not index bytes.
No P99 operation latency or hardware-cache-miss claim follows from these aggregate measurements.
