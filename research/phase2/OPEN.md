# Fixed-arrival deployment costs

Six rounds. CPU includes busy-spin producer, client and server. Throughput = completed / fully drained wall; it is not offered-rate success. Pxx are due-to-reply. Saturated/drop rows do not have equal completed work. RSS/PSS are summed sampled deployment peaks.

| work / offered/s | engine | completed/s | CPU ns/completed | RSS MiB | PSS MiB | P50 us | P95 us | P99 us | P99.9 us | total dropped |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| mix / 160000 | nazo-wire | 159,999.8 | 18,418.2 | 10.67 | 7.30 | 9.68 | 11.36 | 17.54 | 3,189.25 | 0 |
| mix / 160000 | redis | 159,999.7 | 18,578.7 | 16.29 | 12.22 | 10.65 | 13.40 | 29.20 | 4,242.43 | 0 |
| mix / 160000 | valkey | 159,999.8 | 18,481.3 | 15.02 | 10.99 | 10.52 | 12.82 | 22.77 | 560.00 | 0 |
| read / 60000 | nazo-wire | 60,000.0 | 29,817.6 | 10.85 | 7.53 | 10.29 | 14.65 | 20.69 | 1,936.13 | 0 |
| read / 60000 | redis | 60,000.0 | 31,138.9 | 16.26 | 12.19 | 11.46 | 15.65 | 23.71 | 2,373.63 | 0 |
| read / 60000 | valkey | 60,000.0 | 31,040.3 | 15.06 | 11.05 | 11.49 | 15.31 | 24.50 | 3,307.52 | 0 |
| read / 160000 | nazo-wire | 159,999.8 | 18,409.4 | 10.69 | 7.38 | 9.62 | 11.31 | 18.47 | 3,939.33 | 0 |
| read / 160000 | redis | 159,999.8 | 18,555.3 | 16.38 | 12.26 | 10.61 | 13.62 | 54.17 | 5,896.19 | 0 |
| read / 160000 | valkey | 159,999.8 | 18,490.9 | 15.13 | 11.08 | 10.52 | 13.77 | 389.18 | 10,889.22 | 0 |
| read / 260000 | nazo-wire | 259,999.5 | 13,454.4 | 10.75 | 7.38 | 9.38 | 20.65 | 733.44 | 3,520.51 | 0 |
| read / 260000 | redis | 237,541.5 | 12,410.3 | 16.70 | 12.64 | 124,026.88 | 139,329.54 | 141,230.08 | 141,819.90 | 179,537 |
| read / 260000 | valkey | 227,656.8 | 12,786.1 | 15.49 | 11.42 | 144,637.95 | 146,407.42 | 148,176.89 | 148,897.79 | 298,152 |
