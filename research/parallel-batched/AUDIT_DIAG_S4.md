# S4 diag-s4 independent review

Reviewed 2026-12-01T01:25:57.026672+00:00. Measured ELF `e7f8a3504d2293c982b312da805bcffc21b0478c2d9becf9007ae095a10a5285`.

**24/24 original process receipts and 12/12 raw traces pass independent reconstruction.** No new performance process was run. The process CPU markers match the exact Rust endpoints; initial counters are zero; worker intervals and CPU deltas close; all complete frames, per-FD totals, sync counts and batch-weighted counts equal actual operations. Within the count traces every operation has two writes; no pending frame or parser/I/O error remains. Retained samples reproduce peak and endpoint RSS/PSS. Total verified operations: 125,979; memory samples: 1,615.

## Four callers, 4 KiB: same-ELF count controls

| Path | sync/op q | Mean sync L (µs) | Overlap O | Operations/sync | Singleton sync share | Write syscall wall/op (µs) |
|---|---:|---:|---:|---:|---:|---:|
| S4 ELF serial | 0.411010 | 425.826 | 0.896757 | 2.4330 | 14.74% | 10.017 |
| S4 gated parallel | 0.506620 | 603.812 | 1.627133 | 1.9739 | 2.61% | 29.081 |

These are separate per-metric medians. Every actual window independently satisfies `throughput = O / (q L)` (L in seconds); paired factorization is also checked. O is summed sync wall divided by the full measured CPU-window wall: it is mean in-flight sync occupancy, not CPU cores and not the conditional number of busy lanes.

- Serial q by repetition: 0.41089, 0.41101, 0.41398.
- S4 q by repetition: 0.51094, 0.50662, 0.50563.
- Same-cohort S4/serial q: 1.24351, 1.23262, 1.22138.

S4 repeatedly forms batches close to two requests while retaining O above 1 in these instrumented runs. Its sync count per operation still exceeds serial. This supports the declared batching mechanism without assigning a CPU cost percentage to q. Sync and write wall include waiting and scheduling; the probe does not measure syscall CPU or futex cost.

### Original batch histograms

| Repetition | Same-ELF serial: batch size → sync count | S4: batch size → sync count |
|---:|---|---|
| 0 | 1 → 557, 2 → 1300, 3 → 1214, 4 → 431 | 1 → 178, 2 → 3978 |
| 1 | 1 → 524, 2 → 1374, 3 → 1249, 4 → 407 | 1 → 107, 2 → 3987 |
| 2 | 1 → 561, 2 → 1573, 3 → 1466, 4 → 373 | 1 → 91, 2 → 3993 |

## Historical S3 is a separate cohort

| Cohort | Candidate q divided by its own serial q, per repetition | Median |
|---|---|---:|
| S3 diag-v2 | 1.50094, 1.50748, 1.51234 | 1.50748 |
| S4 diag-s4 | 1.24351, 1.23262, 1.22138 | 1.23262 |

S3 previously recorded q near 0.62; S4 records q near 0.507 here. Those raw numbers belong to different diagnostic cohorts and different ELFs. Only the candidate/own-serial normalization above is used for mechanism consistency. Repetition labels across cohorts are not a common timing block. No direct paired S4/S3 ratio, performance speedup, or CPU attribution is inferred from these two cohorts.

## Quiet/count differences and limits

### 4 callers, 4096 B

| S4 / same-ELF serial metric | Quiet, repetitions 0/1/2 | Count, repetitions 0/1/2 | Strict reversal repetitions |
|---|---|---|---|
| ops_s | 1.19157, 1.27641, 1.08329 | 0.65058, 1.13831, 1.06351 | [0] |
| cpu_ns_op | 0.95465, 0.85306, 0.96896 | 1.79035, 1.10657, 1.08153 | [0, 1, 2] |
| worker_cpu_ns_op | 0.97307, 0.87109, 0.97191 | 1.71746, 1.10726, 1.09890 | [0, 1, 2] |

| Engine | Count/quiet throughput | Count/quiet process CPU/op |
|---|---|---|
| nazo | 1.02340, 1.06556, 1.00000 | 1.00617, 0.87154, 0.95640 |
| nazo_parallel | 0.55876, 0.95027, 0.98175 | 1.88696, 1.13055, 1.06751 |

### 1 callers, 64 B

| S4 / same-ELF serial metric | Quiet, repetitions 0/1/2 | Count, repetitions 0/1/2 | Strict reversal repetitions |
|---|---|---|---|
| ops_s | 0.98465, 1.05366, 1.10688 | 1.15850, 1.07026, 1.10855 | [0] |
| cpu_ns_op | 1.41164, 0.70924, 1.06715 | 1.01654, 0.90277, 0.80402 | [2] |
| worker_cpu_ns_op | 1.32036, 0.73852, 1.05371 | 1.01144, 0.92292, 0.80650 | [2] |

| Engine | Count/quiet throughput | Count/quiet process CPU/op |
|---|---|---|
| nazo | 0.86806, 1.05290, 1.04225 | 1.58236, 0.69944, 1.17429 |
| nazo_parallel | 1.02133, 1.06949, 1.04381 | 1.13948, 0.89029, 0.88475 |

The four-caller S4 quiet diagnostic runs show favorable candidate/serial throughput and CPU ratios in all three rounds. These observations remain diagnostic calibration data, not the formal ranking. Count/quiet changes and ranking reversals show why the counted runs cannot rank candidates or estimate a clean, constant probe overhead. The separately planned multi-ELF adjacent screen must compare frozen baseline, S3, S4 and official Kevy before making a selection.

Single-caller 64 B q is exactly 1 for both paths in all three rounds. These controls do not exercise the two-caller gate boundary. With two callers, the gate can leave the second lane idle while a queued singleton waits for the active lane: this is admission waiting despite having no timer. Neither two-caller progress nor mixed20 reader blocking is established by these write-only diagnostics.

All 24 processes use the throughput pass. P95/P99/P99.9 populations are empty; no latency conclusion is available. RSS/PSS and all original samples remain in the receipts and are checked, but short near-equal resource observations do not establish a general memory advantage.

Evidence: `results/diag-s4/independent-trace-audit.json` retains the reconstructed raw counters, CPU markers, frame/FD closure and input SHA256s; `results/diag-s4/independent-diagnostic-review.json` retains all per-round metrics, own-serial normalizations and quiet/count comparisons. The archived measured ELF and build receipt define this cohort; current source edits are not substituted for it.
