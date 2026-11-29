# Final checkpoint figure review

**Result: passed; no required figure correction.** The actual final PNG was
opened with `view_image`. CSV arithmetic and the exported SVG's actual plotted
coordinates were independently checked using Python standard-library code on
CPU 8. No benchmark, build, matplotlib import or rerender was performed.

## Bound artifacts

| Artifact | SHA-256 |
|---|---|
| `results/summary.csv` | `93edab8ae23eda4f444895dc62b35a45577c47a5aadc69ea61edd7a2829d5328` |
| `results/figures/checkpoint_tradeoffs.png` | `f87ce2f0e91996cddafb5e0bb928ec266b42bb5d8fa5d320103d582d0b1f26bb` |
| `results/figures/checkpoint_tradeoffs.svg` | `42a4f32262551535b80177a1d92f3e4fc76f046e088e95f526ac79bd7c762e54` |
| `plot_checkpoint.py` | `33da0a52798f020eb94988a4c11fa4405306a3559b456c49784e3bf9b6a830e9` |

Both PNG and SVG metadata contain the full matching CSV hash. The inspected
PNG is 3,482 × 1,677 pixels. The CSV has 93 total rows, of which exactly 30 are
checkpoint rows. All 30 have `status=ok`, both eligibility/semantic flags true,
empty audit issues and unique run IDs. Each condition has three parent/candidate
pairs matched on repeat and the complete configuration fields; configuration
is also identical across repeats of a condition.

## All 15 pairs / 45 points

Values below were calculated directly from CSV as candidate divided by parent.
Figure repeat labels 1/2/3 correctly correspond to CSV repeats 0/1/2. Each of the
three SVG panels contains exactly 15 data-marker collections, with one point
per collection; legend markers are separate. All 45 coordinates match the CSV
ratios and intended row/repeat offsets, with maximum coordinate residual
`5.8621e-7` SVG points. Repeat colors and all three ratio-1 reference lines also
match. No repeat is pooled or omitted.

| Work / checkpoint interval | Repeat | Arrival P99 ratio | Cohort CPU/op ratio | Throughput including background drain ratio |
|---|---:|---:|---:|---:|
| read / none | 1 | 0.676556545 | 0.962332005 | 0.999953096 |
| read / none | 2 | 1.264682428 | 1.103820524 | 0.999614371 |
| read / none | 3 | 0.404240033 | 0.949882763 | 1.000046856 |
| read / 100 ms | 1 | 0.272505411 | 1.194694527 | 0.999981151 |
| read / 100 ms | 2 | 0.216157086 | 1.196526518 | 0.999975723 |
| read / 100 ms | 3 | 3.593985161 | 1.194144696 | 0.999947449 |
| mixed20 / none | 1 | 0.251083184 | 1.046728078 | 0.999989698 |
| mixed20 / none | 2 | 359.699258408 | 2.499017581 | 0.560580027 |
| mixed20 / none | 3 | 0.042517005 | 0.809148844 | 1.000574825 |
| mixed20 / 100 ms | 1 | 0.079605262 | 1.241907014 | 1.000087988 |
| mixed20 / 100 ms | 2 | 0.065537802 | 0.829211300 | 1.008100610 |
| mixed20 / 100 ms | 3 | 13.973906674 | 1.029386415 | 0.999985639 |
| split / 100 ms | 1 | 1.498519250 | 1.070781125 | 0.904747056 |
| split / 100 ms | 2 | 1.675027263 | 1.211169740 | 0.882568618 |
| split / 100 ms | 3 | 1.001155402 | 1.034292415 | 0.992511611 |

The plotted columns use exactly `all_arrival_p99_ns`,
`cohort_native_cpu_ns_per_completed`, and
`completed_ops_per_second_including_background_drain`. The severe no-checkpoint
mixed repeat and adverse checkpoint repeats remain visible.

## Layout, range and interpretation

The PNG visibly separates the main title, subtitle, legend, panel titles,
direction labels and footer. Row labels, all markers and the footer are legible
and inside the image. The exported marker geometry, including the 0.55-point
stroke, is entirely inside each axis clipping rectangle. The smallest clearance
is positive at 0.033956 points for an extreme latency marker; the inspected PNG
shows no truncated marker.

| Panel | Scale | Axis limits | Actual ratio range |
|---|---|---|---|
| Arrival P99 | log base 2 | 0.035430837–431.639110090 | 0.042517005–359.699258408 |
| Cohort CPU/op | linear | 0.610078594–2.638938988 | 0.809148844–2.499017581 |
| Completed throughput | linear | 0.505426429–1.305153598 | 0.560580027–1.008100610 |

The latency panel explicitly says log scale; the baseline is labeled parent=1.
Independent horizontal ranges are disclosed. These are point-position plots,
not bar-length comparisons, so the nonzero linear bounds do not imply a false
zero baseline. The throughput range does not magnify tiny deviations around 1.
Lower-is-better labels for latency/CPU and higher-is-better for throughput are
correct. The per-row offered rates (50k/s, 10k/s, 8k/s) and split 3R/1W label
match the corresponding configurations.

The footer identifies CPU as calling-thread cohort CPU including pacing,
measurement work and explicit background tasks; it does not substitute raw
process CPU. It also discloses the shared virtualized host, unverified physical
exclusivity and the inability of three repeats to establish long-term tail
stability. No confidence interval or pooled stability claim appears. This
figure covers the checkpoint parent/candidate comparison only, not a win over
Kevy, Redis or Valkey and not P95/P99.9.
