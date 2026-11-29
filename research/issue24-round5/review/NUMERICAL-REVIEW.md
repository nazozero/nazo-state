# Independent numerical review of the completed round-five matrix

Date: 2026-11-29, Asia/Shanghai. Scope: read-only reconstruction from the
retained JSON records. No measurement, rebuild, test or certificate was
rerun. The only new file is this review.

## Integrity and accounting

The matrix source is `466fac632637e0e1a149b2c37a242685695a83a2`; executed
Rust source is `afa5eb5c6d33b8d6382176f68533e502c94b818b`. Independent
calculations, without calling the project summarizer, verified:

* all **236** rows exactly match their ordered published plan, with no
  missing sequence: **200 throughput** and **36 latency** rows;
* all **52** summary groups have correct repetition counts, retained
  capacity, per-run lists, minima, medians and maxima, including elapsed
  nanoseconds divided by complete operation count;
* all **67** matched family/shape/mode/input-seed groups agree in both
  operation-output checksum and final-state checksum across variants;
* the latency rows report **2,359,296** service-time samples in total;
  summaries are medians/ranges of **per-run** quantiles, not pooled quantiles;
* source file hashes in both manifests match the actual retained files;
  both retained binary hashes match `checks.json`, and the prototype hash
  matches the matrix's before/after hashes;
* `checks.json` records ten successful commands: six prototype tests, four
  verification tests, formatting/strict Clippy/release gates, and the bounded
  GF(2) certificate output (**6,432 cases**, **3,106 accepted**, **32
  cache-only obstructions**, **253 blind-overwrite escapes**). These are
  separate scopes and must not be combined into one experiment count.

The retained startup failure at `45b88f4b081f73df96016937981da141b57486a7`
occurred before any compiler/checker command; it is not a failed mathematical
case or an omitted measurement. The corrected source received its own freeze.

| Evidence file | SHA-256 |
| --- | --- |
| `matrix.jsonl` | `960368a7d2f8d6b689ec2af29c8928c89dccde6eba4f9c7e361d56cc60c97371` |
| `matrix.provenance.json` | `0e14ce99503152eab2a884bd312fbd8f332e0f4f5c5f5234f7b70b54598a2c99` |
| `summary.json` | `fc15cf5e0487306002202b9c50e72f3b099c6507a3c10c4f131f57c8272f9f19` |
| `checks.json` | `705f0a764234fd8712e8fbbf043567db2a5ec267557a8613c1a86a5b84a138a8` |

Raw latency vectors are intentionally not retained. This review verifies
aggregation of the recorded run quantiles and the reviewed quantile code;
it does not reconstruct those quantiles from absent individual samples.

## Throughput: include the controls and variation

One grid unit is a mutation followed by one raw read and one column read.
Every comparison below uses five matched input seeds. `E/F` means eager
nanoseconds per unit divided by factored nanoseconds per unit; values above
one favor factored. Same-seed pairing matches logical input, not simultaneous
execution conditions on this shared host.

| Grid; point mutations | Eager median ns/unit | Factored median ns/unit | Ratio of medians E/F | Median of seed-paired E/F | Paired E/F range |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1×1×1; 20% | 17.843 | 16.907 | 1.055 | 1.103 | 0.072–3.382 |
| 32×16×1; 20% | 24.848 | 19.189 | 1.295 | 1.346 | 0.605–4.033 |
| 32×256×1; 20% | 216.835 | 34.415 | 6.301 | 6.301 | 1.231–34.229 |
| 32×256×1; 95% | 40.719 | 35.645 | 1.142 | 1.142 | 0.645–2.396 |
| 32×1024×1; 20% | 627.321 | 36.815 | 17.040 | 17.391 | 1.694–18.093 |
| 32×1024×1; 100% | 18.822 | 20.421 | 0.922 | 1.067 | 0.256–5.101 |
| 32×1024×2; 20% | 20.707 | 16.934 | 1.223 | 1.303 | 0.134–5.397 |

The largest positive grid comparison retains every run:

| Seed | Eager ns/unit | Factored ns/unit | E/F |
| --- | ---: | ---: | ---: |
| 11 | 647.100 | 36.932 | 17.521 |
| 23 | 666.114 | 36.815 | 18.093 |
| 37 | 130.912 | 34.674 | 3.776 |
| 51 | 627.321 | 36.071 | 17.391 |
| 79 | 562.138 | 331.821 | 1.694 |

All five favor factored for this case, but the eager range is
**130.912–666.114 ns/unit** and factored range is
**34.674–331.821 ns/unit**. A bare “17× faster” statement would hide the
observed spread and imply more precision than this campaign supports.

Pure-point median time is higher for factored, while the paired median
ratio points the other way. Retain both facts: there is no robust measured
pure-point advantage, and these noisy runs do not establish a stable
regression magnitude. The even-replica case has no aggregate-maintenance
fanout to remove; its throughput variation likewise does not establish an
algebraic benefit. The operation counts are 16,384 per throughput run,
except 4,096 for the even-replica case; there is no long steady-state
measurement hidden behind these medians.

The factored/eager retained representations in the largest odd case are
270,696/270,688 bytes respectively: the additional image costs eight bytes.
These capacities include struct size, not the common retained expected
state, input trace, allocator slack, full process RSS or teardown.

## Latency: medians and complete run ranges

Each row below summarizes three separate 65,536-operation latency runs.
Entries are **median [minimum, maximum]**, in nanoseconds.

| Case and variant | P95 | P99 | P99.9 |
| --- | ---: | ---: | ---: |
| 32×1024×1, 20%, eager | 486 [456, 567] | 600 [593, 41,931] | 104,170 [919, 127,401] |
| 32×1024×1, 20%, factored | 127 [78, 128] | 170 [166, 231] | 312 [287, 39,847] |
| 32×1024×1, 100%, eager | 85 [80, 86] | 98 [97, 156] | 160 [155, 19,501] |
| 32×1024×1, 100%, factored | 62 [52, 78] | 79 [67, 89] | 145 [116, 191] |
| 32×1024×2, 20%, eager | 82 [71, 88] | 125 [119, 150] | 207 [196, 260] |
| 32×1024×2, 20%, factored | 92 [92, 111] | 110 [110, 173] | 229 [216, 335] |

For the principal mixed odd case, the largest observed single factored
operation is **21,828,651 ns**, versus **5,115,493 ns** for eager. Thus even
the favorable P99.9 medians do not support a blanket tail-stability claim.
In the zero-feedback even control, factored P50/P95/P99.9 medians are
66/92/229 ns versus eager 42/82/207 ns. These contrary results remain part
of the accepted evidence.

## Admissible interpretation

The source/proof removes a specific vector of repeated aggregate writes;
the broad-column mixed cases show favorable exploratory timings for its
complete declared operation path. The timings do not identify how much of
their spread comes from scheduling, cache state, virtualization, frequency
or other causes. Physical exclusivity and topology are unverified, and the
cycles PMU probe returned `ENOENT`; cycle/instruction/miss/allocation counts
remain null. Logical affinity to CPU 0 does not remedy those limitations.

The useful claim is a correctly implemented and independently checked
work-elimination construction with observed benefits in stated regimes,
plus retained control and tail counterevidence. It is not a calibrated
physical speedup, a causal tail-latency explanation, a new improvement over
ordinary global lazy tags, a repair of the predecessor convolution workload,
or an engine-level comparison with Valkey/Kevy. No rerun was performed to
replace inconvenient results.
