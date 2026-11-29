# Independent numerical review: fixed-tree native incidence

Reviewer: `bounds_review`, 2026-11-29. This review independently parses and
recomputes retained JSON evidence. It does not execute the measurement binary,
source generator, project summarizer, tests, compiler or any earlier campaign.
The reviewer is distinct from the measurement operator and source author;
the source author's separate actual-ELF inspection must not be described as
an independent nonauthor code-generation review. The static review is
[BOUNDARY-SOURCE-REVIEW.md](BOUNDARY-SOURCE-REVIEW.md).

## 1. Audit result and complete execution plan

**All retained numerical aggregates and identity checks agree.** No correction
to `boundary-summary.json` is required. I reconstructed every planned case,
shuffle order, seed, repetition and operation count independently, compared
all 141 rows with their ordered plan entries, and recomputed all summary
`all`, minimum, median and maximum values directly from the JSONL records.

The fixed plan has seven throughput cases, three variants and five seeds
`11,23,37,51,79`, giving **105 throughput invocations**. Four of those cases
also have three latency seeds `11,23,37`, giving **36 latency invocations**.
There are 33 aggregate groups and **47 matched triples**. Every shape is
128 rows by 128 columns. Each throughput invocation measures 16,384 units;
each latency invocation measures 65,536 units. The plan therefore contains
**4,079,616 measured units**, including **2,359,296 latency samples** across
the three variants. This count is not a pooled latency distribution.

For each triple I checked the two digests, all five mutation request counts,
initial/maximum/final incidence and tree-boundary statistics, native key
counts, and map capacities. All agree. In every row, request counts sum to
the operation count and final keys equal initial keys plus requested
insertions minus requested removals for the legal generated trace. Initial
keys equal `2*rows*columns - initial_incidence_members`, consistent with one
native key per cell and a second key where parity is zero.

Endpoint representation sizes have distinct meanings and were checked
against the common topology statistics: eager stores actual odd incidence;
reference stores `rows*columns - incidence_members`; tree stores boundary
members. These are not interchangeable memory metrics. All 36 latency rows
have monotone reported quantiles and exactly 65,536 samples; throughput rows
have no per-unit quantiles. All four unavailable measurement fields remain
null: BTree-node bytes, allocator calls, CPU cycles and cache misses.

## 2. Source, binary and gate binding

Matrix source commit:
`b3e9a72532474f62e3a9113552843ffa9e16531a`.
Executed Rust source/checks commit:
`cdefaf1f82780aa6892b69ba09dd98c8b94c2ef9`.
All twelve provenance source hashes match both current files and their Git
objects at the matrix commit. The eleven successful-check source hashes also
match their Git objects at the executed-source commit. All five dynamic
dependency source/manifest/toolchain/lockfile hashes equal those retained in
R5; the old crate was not silently modified for these comparisons.

The actual release binary matches the successful-check receipt and the
matrix's before/after digest:

```text
9c3badceb8ddff56ae7ca52eaddc378cc66a48f0e77ae7daefeb351d6ba0bcdc
```

The library and main hashes remain those independently inspected before the
new gates:

```text
lib.rs   d2d4bc743b2ea0b226ca4ce43040675a496762cdfaf752f7cae0f31dc290b350
main.rs  823acd5252f7161fd08cf7685be18ea2bf3df48e210c3b6246fcfc671ef103b5
```

The checks runner hash is
`b7247b8f5478a8eed569913153fa7f09cbac7e82ab17c71ec4b8f600429cf1d1`;
the matrix runner hash is
`7ac839af4497baf1bf6d8f8e4b51c3ae446e27050d2076110610a9df1a72e8cc`.
The retained gate receipt records five successful commands: exact compiler
identification, formatting check, **three new passing tests**, strict Clippy,
and release build. It identifies Rust **1.100.0**, LLVM 23.1.5 and the
`x86_64-unknown-linux-gnu` host; the manifest is Edition 2024. No earlier
crate's tests are counted as newly executed tests here.

| Evidence file | SHA-256 |
|---|---|
| `boundary-matrix.jsonl` | `8f265b36a4d5eaef5b6c45a545f99555ba6bb62dd3b14ea3218f1704c96ccb57` |
| `boundary-matrix.provenance.json` | `ae1bf41451e7b91d70645ef92d7ecbdde9f0073bd9bd030906959e961921dbde` |
| `boundary-summary.json` | `848bff8b588ddd1169b9a594026205891a6f9de29d0bb8250f9ef57259fa6a00` |
| `boundary-checks.json` | `8135e57b42fe56785fb6a6eadbd3af6eac43a5c6cbe6221961637134c8c43e5f` |

## 3. Timing unit and the three controls

E denotes `boundary-eager`: row tags, actual logical column sums, and actual
odd columns indexed per row. R denotes `boundary-reference`: fixed-J
reference, current parity exceptions, and one total-tag image. T denotes
`boundary-tree`: current incidence differences on one fixed heap tree and
subtree tag sums. E and R are the unchanged dynamic implementations, compiled
into the new executable. All use the same native entry/payload layout and
deterministic hasher.

Every timed unit includes one mutation, one key read (possibly missing), and
one column query. Feedback also reads its source column within the mutation.
Insert allocation and removed-Box consumption/deallocation are timed. The
point/churn parameters select mutation probabilities; the remaining requests
are feedback. These are not timings of one isolated raw store or one isolated
tree operation. Churn remains bounded by the declared pool and anchor model.

All cases use the same fixed tree; no per-case transform selection or
reference reset occurs. However the initial subtree family is supplied, and
has the same subtree indicator in every column. Its initial H is rank one.
A reference specialized to that supplied subtree could retain its tag sum
plus current exceptions; it was not benchmarked. Winning against E and fixed-J
R therefore does not establish superiority over every possible low-rank
reference or specialized decoder.

## 4. All seven throughput cases

Values are ns per whole measured unit: median followed by the full range of
five runs. Decimal display is rounded; the evidence retains exact integer
elapsed nanoseconds and operation counts.

| Initial family; point/churn % | E median [min, max] | R median [min, max] | T median [min, max] |
|---|---:|---:|---:|
| Constant J (`grid,0`); 20/30 | 221.959656 [205.840820, 242.604736] | 97.620605 [78.364868, 166.940491] | 116.216980 [105.589050, 185.997009] |
| Zero H (`grid,128`); 20/30 | 89.291260 [75.095886, 108.835999] | 635.846863 [522.662354, 4121.035400] | 148.312988 [119.869995, 153.191711] |
| Subtree at label 1; 20/30 | 180.872559 [142.110840, 330.549805] | 330.731079 [310.456482, 376.213684] | 132.015015 [105.119934, 151.713623] |
| Cyclic interval width 64; 20/30 | 156.836670 [139.289246, 211.591675] | 336.315247 [304.159790, 404.682129] | 387.598572 [369.959534, 474.725586] |
| Irregular 50%; 20/30 | 193.616211 [174.396729, 217.209839] | 328.565979 [312.677979, 1309.723755] | 415.967712 [397.976868, 648.451477] |
| Constant J; 100/0 | 64.750732 [51.191650, 74.563599] | 57.409058 [49.123962, 73.111145] | 63.291809 [54.091797, 74.600342] |
| Subtree at label 1; 20/70 | 160.885437 [143.980225, 279.884216] | 355.267395 [331.543823, 794.434265] | 203.832153 [175.406311, 417.333130] |

Ratios below divide control time by tree time, so values above one favor T.
Ratios of group medians and medians of same-seed ratios are both reported;
neither can silently replace the other.

| Family; point/churn % | Group medians E/T | Paired E/T median [min, max] | Group medians R/T | Paired R/T median [min, max] |
|---|---:|---:|---:|---:|
| Constant J; 20/30 | 1.909873 | 1.771177 [1.193351, 2.297632] | 0.839986 | 0.758372 [0.727322, 0.897544] |
| Zero H; 20/30 | 0.602046 | 0.600808 [0.584243, 0.733826] | 4.287196 | 5.064331 [3.524050, 26.901164] |
| Subtree; 20/30 | 1.370091 | 1.386249 [1.177900, 2.178775] | 2.505254 | 2.353722 [2.179970, 3.578900] |
| Interval; 20/30 | 0.404637 | 0.386496 [0.330373, 0.506111] | 0.867690 | 0.824848 [0.804441, 0.919179] |
| Irregular; 20/30 | 0.465460 | 0.431389 [0.334967, 0.487290] | 0.789883 | 0.775998 [0.506693, 3.290954] |
| Constant J; 100/0 | 1.023051 | 0.946385 [0.817668, 1.178092] | 0.907054 | 0.880777 [0.821748, 1.351612] |
| Subtree; 20/70 | 0.789304 | 0.789304 [0.388059, 1.570640] | 1.742941 | 1.680305 [0.794434, 4.458166] |

The results distinguish several claims that must not be merged:

- **Zero H:** the tree removes the fixed-J representation's dense cancellation
  penalty. T is faster than R in all five pairs, but **slower than E in all
  five pairs**. The improvement over R does not establish a new best decoder
  for zero incidence.
- **Subtree, 20/30:** T is faster than both controls in all five pairs. The
  group-median ratios are approximately 1.37 against E and 2.51 against R.
  These remain observations of the bounded trace and the three chosen
  representations, including the supplied-shape limitation above.
- **Constant J:** T wins against E but loses to R in all five paired traces.
  The more general tree's logarithmic tag maintenance is not free.
- **Interval:** T loses to both controls in every paired trace, with about
  2.47 times E's group-median time. The compact interval description does
  not match this tree's favorable geometry.
- **Irregular:** T loses to E in every paired trace and to R in four of five.
  R's seed-23 run is 1309.723755 ns/unit, versus T's 397.976868; this favorable
  pair for T coexists with its adverse group medians and remains retained.
- **Pure points:** E/T's ratio of medians is 1.023051 but its median paired
  ratio is 0.946385, with both orderings observed. This does not support a
  stable tree advantage over E. R has the smaller group median and beats T
  in four of five pairs.
- **Subtree, 20/70:** T loses to E in four of five pairs, reversing the
  lower-churn result. It wins against R in four of five. Seed 51 has T
  417.333130 ns/unit, slower than both E 161.950012 and R 331.543823. Increased
  topology repair is part of the operation and cannot be omitted from the
  comparison.

## 5. Current boundary counts, not initial-degree promises

The table reports ranges over the five throughput traces. Maximum means the
maximum after completed logical operations within each trace, not a bound
on arbitrary topology.

| Initial family; point/churn % | Initial total boundaries | Initial maximum column degree | Maximum total boundaries [range] | Maximum column degree [range] |
|---|---:|---:|---:|---:|
| Constant J; 20/30 | 128 | 1 | 890–919 | 22–25 |
| Zero H; 20/30 | 0 | 0 | 769–799 | 21–24 |
| Subtree; 20/30 | 128 | 1 | 886–915 | 22–25 |
| Interval; 20/30 | 8382 | 66 | 8463–8505 | 76–80 |
| Irregular; 20/30 | 8089–8253 | 77–81 | 8181–8311 | 80–84 |
| Constant J; 100/0 | 128 | 1 | 128 | 1 |
| Subtree; 20/70 | 128 | 1 | 913–946 | 23–27 |

Longer latency traces expand the observed ranges: subtree 20/30 reaches total
915–931 and column degree 22–27; zero H reaches total 793–815 and degree
22–26; irregular reaches total 8190–8316 and degree 82–84. A description such
as “one boundary per column” applies only to the initial subtree, not the
full dynamic trace. The maximum 27 is still a retained-workload observation,
not a promise for arbitrary future membership.

The interval's initial count can also be checked algebraically, without
executing its generator. There is one half-width cyclic interval for every
start label on 128 nodes. The root is active for 64 starts. For an edge from
v to parent(v), with label distance `d=v-parent(v)<=64`, the two endpoints
have different membership for exactly `2d` starts. Summing these differences
over all 127 edges gives `64+2*4159=8382` total boundaries, agreeing with the
receipts. This is a direct example of substantial coordinate output despite
a compact supplied input description.

## 6. Complete latency medians and ranges

Each cell is the median of three **per-run** values, followed by its observed
range. All units are ns. The last column is the median of the three run
maxima, not a pooled maximum; its upper range endpoint is the largest sample
retained for that case and variant. No latency cases were planned for the
interval family or the 20/70 subtree family, so their tails are not measured.

| Family; variant | P50 [range] | P95 [range] | P99 [range] | P99.9 [range] | Run maximum median [range] |
|---|---:|---:|---:|---:|---:|
| Zero H; E | 126 [124,128] | 216 [207,222] | 289 [262,303] | 440 [399,638] | 167892 [101123,281897] |
| Zero H; R | 586 [559,600] | 776 [738,817] | 905 [896,1111] | 20370 [12969,48928] | 335083 [290744,947566] |
| Zero H; T | 144 [136,147] | 295 [274,311] | 387 [355,408] | 659 [534,717] | 239780 [222695,286719] |
| Subtree 20/30; E | 183 [176,193] | 428 [405,512] | 513 [480,659] | 3130 [959,3792] | 1140421 [358153,2451904] |
| Subtree 20/30; R | 352 [339,353] | 455 [439,605] | 547 [516,757] | 17021 [12730,21726] | 344021 [177145,1932631] |
| Subtree 20/30; T | 136 [131,137] | 289 [283,295] | 378 [361,385] | 641 [492,684] | 274332 [64994,597685] |
| Irregular; E | 232 [230,294] | 315 [314,566] | 384 [380,10136] | 1095 [660,82088] | 482621 [129406,3666905] |
| Irregular; R | 369 [343,369] | 458 [442,673] | 520 [497,2438] | 1261 [824,30748] | 549179 [128079,2870324] |
| Irregular; T | 399 [393,413] | 566 [566,591] | 684 [677,735] | 7588 [2713,21623] | 223770 [132629,1488403] |
| Pure points; E | 93 [86,99] | 136 [129,157] | 169 [166,237] | 275 [262,471] | 139563 [99041,1643929] |
| Pure points; R | 84 [83,92] | 123 [122,136] | 143 [140,176] | 225 [189,284] | 167166 [26300,332500] |
| Pure points; T | 86 [84,90] | 126 [124,133] | 149 [144,173] | 241 [237,298] | 206449 [92120,523594] |

Zero-incidence T has worse median P50 through P99.9 than E, and its largest
sample **286,719 ns** is slightly larger than E's **281,897 ns**. The
subtree 20/30 family favors T on the reported medians and largest samples.
Irregular T has a worse median P99.9, **7,588 ns**, than E's **1,095 ns** or
R's **1,261 ns**, despite its smaller observed largest sample. This prevents
using that one favorable maximum as a general tail claim.

Pure-point T's largest sample is **523,594 ns**, above R's **332,500 ns**.
Its median run maximum, **206,449 ns**, exceeds both E's **139,563 ns** and
R's **167,166 ns**. These adverse observations must accompany the otherwise
close central quantiles. All three variants' globally largest retained samples
occur in the irregular seed-37 case: E 3,666,905 ns, R 2,870,324 ns and T
1,488,403 ns. Cross-case global maxima are not a substitute for matched
case-wise results.

The evidence retains per-run quantiles and sample counts, not every raw
latency sample. I checked their aggregation and ordering and had inspected
the nearest-rank source rule, but cannot reconstruct a quantile from
unretained individual timestamps. Latency instrumentation is separate from
the throughput timing loop.

## 7. Interpretation and limitations

Setup includes constructing native maps, Boxes and representation indexes
from existing inputs. For the subtree 20/30 case, setup medians E/R/T are
3,821,076 / 2,543,094 / 2,818,306 ns; for zero H they are
4,710,685 / 5,630,398 / 5,550,874 ns. This work has not disappeared from
the tree representation. Input/trace/oracle construction and full teardown
are excluded from those timing scopes, with their allocations still resident.

All runs have recorded logical affinity `[0]` and explicitly lack physical
exclusivity. The provenance references the earlier failed cycle-counter
probe, with matching receipt hash; **no new PMU measurement** occurred.
Source and binary identity are verified, but shared-host samples do not
identify causal cache, branch, allocator or scheduler contributions. Neither
the repeats nor the ranges provide statistical confidence intervals or a
worst-case latency guarantee. Full BTree/hash/allocator memory usage is not
measured, and the extra subtree array is a charged cache.

The measured conclusion is that one fixed current-incidence transform can
avoid the old fixed-reference cancellation cost and support local native
membership repair, with favorable observed performance on the selected
low-churn subtree trace. It also pays real ancestor maintenance, derivative
repair and query support costs, and loses in several retained controls. It
neither dominates the existing eager representation nor certifies a globally
optimal basis. Arbitrary label-universe growth, dynamic chart selection,
TTL, concurrency and durable transactions remain outside this new witness.
