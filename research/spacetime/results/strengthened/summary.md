# Component measurements

Source commit: `36367bb76f39c442255c6cd2c212ca1cd66927bc`. All 520 retained trials are in `trials.csv`.

Units below are ns per timed API operation (median, with minimum–maximum across trials).
A sweep-only row measures a complete sweep; `renew_min_sweep` averages a mixed renewal/sweep sequence.
`renew_extend_lifecycle` includes renewal and both final cleanup calls. These rows are not interchangeable.

Tree/flat is the same-layout comparison. Heap also changes placement and indirection.
These sequential volatile component timings do not establish a full-engine concurrency or durability gain.

## n=65,536; cells=4,096; concentrated

| Scenario | Flat ns/op [range] | Global-flat ns/op [range] | Tree ns/op [range] | Global-flat / tree | Heap ns/op [range] |
| --- | ---: | ---: | ---: | ---: | ---: |
| one_due_sweep | 176,175.00 [163,984.00–400,476.00] | 199,810.00 [170,608.00–414,699.00] | 162,283.00 [160,451.00–173,961.00] | 1.231× | 1,309.00 [1,087.00–1,441.00] |
| sparse_sweep | 184,789.00 [161,673.00–257,241.00] | 196,067.00 [171,045.00–320,506.00] | 166,722.00 [160,862.00–242,153.00] | 1.176× | 6,126.00 [5,615.00–7,060.00] |
| renew_min_sweep | 89,106.88 [83,108.62–102,972.78] | 90,251.28 [85,436.75–109,407.50] | 93,409.06 [84,819.72–392,431.44] | 0.966× | 76.19 [62.78–5,039.44] |

Ratios above 1 mean the tree took less time for this specific measured sequence; they are not overall scores.

## n=262,144; cells=256; uniform

| Scenario | Flat ns/op [range] | Global-flat ns/op [range] | Tree ns/op [range] | Global-flat / tree | Heap ns/op [range] |
| --- | ---: | ---: | ---: | ---: | ---: |
| read_no_ttl | 33.33 [32.10–35.14] | 34.81 [34.44–36.69] | 33.50 [31.70–67.26] | 1.039× | 40.28 [39.46–40.95] |
| read_ttl | 38.09 [37.50–41.83] | 38.32 [37.32–40.67] | 37.83 [36.74–42.18] | 1.013× | 45.15 [41.63–45.79] |
| renew_extend | 41.60 [40.12–43.03] | 42.44 [38.56–44.47] | 44.86 [41.70–46.46] | 0.946× | 193.16 [188.34–269.45] |
| renew_shorten | 43.79 [41.34–46.84] | 43.29 [41.48–49.47] | 112.14 [108.04–149.43] | 0.386× | 498.50 [457.76–503.86] |
| renew_extend_lifecycle | 47.23 [44.58–97.67] | 47.78 [45.04–50.31] | 47.74 [46.43–50.04] | 1.001× | 343.69 [339.82–399.80] |
| one_due_sweep | 4,264.00 [3,818.00–4,916.00] | 4,162.00 [3,991.00–4,503.00] | 3,889.00 [3,549.00–4,920.00] | 1.070× | 1,401.00 [1,273.00–1,546.00] |
| sparse_sweep | 568,929.00 [521,813.00–763,326.00] | 579,450.00 [559,902.00–596,600.00] | 689,518.00 [522,090.00–850,467.00] | 0.840× | 22,027.00 [20,651.00–23,042.00] |
| dense_sweep | 2,646,473.00 [2,495,625.00–2,816,534.00] | 2,618,756.00 [2,553,580.00–2,723,994.00] | 2,607,265.00 [2,596,196.00–2,706,140.00] | 1.004× | 13,992,995.00 [13,913,663.00–17,109,860.00] |
| no_due_sweep | 462.56 [393.50–536.89] | 12.58 [12.05–12.67] | 11.21 [10.92–13.55] | 1.123× | 12.72 [12.46–13.33] |
| renew_min_sweep | 3,512.27 [3,400.72–3,659.11] | 3,641.39 [3,621.47–3,871.45] | 3,589.33 [3,453.38–3,609.44] | 1.015× | 25.24 [24.43–25.74] |

Ratios above 1 mean the tree took less time for this specific measured sequence; they are not overall scores.

## n=262,144; cells=4,096; uniform

| Scenario | Flat ns/op [range] | Global-flat ns/op [range] | Tree ns/op [range] | Global-flat / tree | Heap ns/op [range] |
| --- | ---: | ---: | ---: | ---: | ---: |
| read_no_ttl | 36.56 [33.86–37.48] | 36.69 [36.12–39.60] | 36.75 [35.44–37.82] | 0.998× | 39.74 [36.11–48.86] |
| read_ttl | 40.91 [38.04–42.15] | 39.70 [39.39–44.00] | 40.68 [38.73–41.38] | 0.976× | 44.29 [43.59–50.47] |
| renew_extend | 45.43 [42.38–47.40] | 45.57 [44.99–52.18] | 46.41 [44.78–47.92] | 0.982× | 194.58 [185.41–196.77] |
| renew_shorten | 48.28 [46.05–51.44] | 50.39 [46.80–51.67] | 184.07 [173.18–193.21] | 0.274× | 469.42 [466.43–527.95] |
| renew_extend_lifecycle | 50.24 [49.49–53.45] | 48.74 [48.27–53.42] | 51.28 [49.47–53.65] | 0.951× | 340.05 [334.75–360.59] |
| one_due_sweep | 5,879.00 [5,055.00–7,660.00] | 10,272.00 [8,522.00–10,524.00] | 1,620.00 [1,433.00–1,842.00] | 6.341× | 1,302.00 [1,147.00–1,847.00] |
| sparse_sweep | 73,829.00 [68,245.00–74,440.00] | 75,920.00 [75,437.00–148,420.00] | 83,619.00 [83,397.00–116,328.00] | 0.908× | 24,340.00 [21,316.00–3,204,536.00] |
| dense_sweep | 2,948,320.00 [2,752,430.00–3,174,076.00] | 2,923,037.00 [2,626,624.00–3,003,815.00] | 2,951,647.00 [2,749,098.00–3,451,507.00] | 0.990× | 16,188,044.00 [12,888,644.00–21,069,188.00] |
| no_due_sweep | 5,189.91 [4,557.97–6,255.00] | 12.60 [12.00–15.15] | 11.10 [10.99–11.30] | 1.135× | 12.88 [12.55–15.17] |
| renew_min_sweep | 311.79 [300.12–325.51] | 316.51 [306.59–333.27] | 338.42 [321.03–406.34] | 0.935× | 33.29 [31.34–36.92] |

Ratios above 1 mean the tree took less time for this specific measured sequence; they are not overall scores.

## n=1,048,576; cells=4,096; uniform

| Scenario | Flat ns/op [range] | Global-flat ns/op [range] | Tree ns/op [range] | Global-flat / tree | Heap ns/op [range] |
| --- | ---: | ---: | ---: | ---: | ---: |
| one_due_sweep | 8,015.00 [7,443.00–10,663.00] | 10,883.00 [7,981.00–12,162.00] | 3,247.00 [2,870.00–6,047.00] | 3.352× | 2,039.00 [1,618.00–5,632.00] |
| sparse_sweep | 1,243,494.00 [1,179,030.00–1,649,196.00] | 1,351,338.00 [1,167,839.00–1,552,925.00] | 1,312,908.00 [1,106,386.00–1,428,728.00] | 1.029× | 147,754.00 [131,079.00–239,818.00] |
| renew_min_sweep | 1,058.88 [1,024.04–1,110.26] | 1,059.00 [1,051.41–1,078.28] | 1,079.93 [1,072.75–1,093.39] | 0.981× | 41.58 [37.85–80.95] |

Ratios above 1 mean the tree took less time for this specific measured sequence; they are not overall scores.

## Counter interpretation

`examined` counts resident records passed to filtering, or expired heap roots removed; it omits empty buckets and heap repair reads.
`summary_reads` counts eligibility probes; `summary_writes` counts logical auxiliary-slot changes, not CPU loads/stores or cache lines.
`cell_visits` follows each engine's documented definition. RSS is the whole process including the harness, not index bytes.
No P99 operation latency or hardware-cache-miss claim follows from these aggregate measurements.
