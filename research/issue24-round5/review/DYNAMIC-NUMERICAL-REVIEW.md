# Independent numerical review: native dynamic membership

Reviewer: `bounds_review`, 2026-11-29. This is a read-only reconstruction of
retained evidence, followed by this review file. No compiler, test, benchmark,
measurement executable or project summarizer was executed by the reviewer.
The source author and measurement operator are different agents from this
reviewer. This review follows [DYNAMIC-MEMBERSHIP-REVIEW.md](DYNAMIC-MEMBERSHIP-REVIEW.md).

## 1. Evidence and source binding

**Accepted, within the stated workload and timing model.** Independent Python
parsing reproduced every summary field from the JSONL records, including the
ordered `all` arrays, minimum, median and maximum. No numerical correction to
the retained summary is needed.

The fixed plan contains exactly **104 invocations**: eight throughput cases
times two variants times five seeds, and four latency cases times two variants
times three seeds. Throughput seeds are `11,23,37,51,79`; latency uses the first
three. I reconstructed the published case list, shuffle order, operation
counts and repetition indices independently, then checked every row against
its ordered plan entry. There are 24 summary groups, 52 matched trace pairs,
80 throughput rows and 24 latency rows. Each throughput invocation performs
16,384 measured units; each latency invocation performs 65,536. The records
therefore describe 2,883,584 measured units and 1,572,864 latency samples across
both variants. The latter number is a sum of sample counts, not a pooled
quantile or a count of independent workloads.

For all 52 pairs I checked equality of stream and final checksums, mutation
request counts, initial/maximum/final exception counts and degrees, initial
and final key counts, and map capacities. The five mutation request counts
sum to the operation count in every row. Initial exception membership equals
`columns * initial_degree`; the native initial key count is
`rows * columns + initial_exception_members`. Final key counts also equal
initial keys plus insertion requests minus removal requests for these legal
generated traces. At each recorded endpoint, factored parity membership
equals exception membership and eager parity membership equals
`rows * columns - exception_members`.

The published matrix source commit is
`363dd73e38848be8373c98908c185c9d29ca15b2`. The executed Rust source and
successful checks bind to `776823096460a516dda7bf772a87530c858134ce`.
All seven source hashes in provenance match the current files and their Git
objects at the matrix source commit. The six overlapping successful-check
source hashes also match their Git objects at the executed-source commit.
The actual release binary hash matches the check receipt and both the before
and after matrix hashes:

```text
efd003f0f3ab7ff550190e04906436e5ecf608883000be1425b5b39dfd393805
```

The executed library SHA-256 is
`2044b1509a7bc9df250e5e97db30e5c98b52a92b74c1ef8348265c7da2a9f6de`;
the main program SHA-256 is
`19e1eb4db532d2acea9339c2e0a87e5ca3483dc6c659a05b866e37a4a5eea968`.
The checks runner SHA-256 is
`3a13ca5286866581e3971befeecadfc0c1b0ffa04761de102de81e1ef6e1287d`;
the matrix runner SHA-256 is
`9ea067b75089af3e14f331bdf66ec1f2fa98862aeaf8a5e3b41e9789240be256`.

Successful checks retain Rust **1.100.0**, host `x86_64-unknown-linux-gnu`,
LLVM 23.1.5, formatting, four passing tests, clippy with `-D warnings`, and a
release build. The crate specifies Edition 2024. All five recorded commands
returned zero. The earlier failed compile receipt is preserved: commit
`5ea541e1f539a662b3a74b5e3faacbdf90167472` failed type checking because the
two borrowed `View` constructors inferred `Box<V>` instead of `V`. I checked
the correction: exactly the two payload expressions changed from
`&entry.payload` to `entry.payload.as_ref()`. The numerical evidence is bound
to the corrected source, not the initially reviewed uncompiled hash. The
failure is not a measured performance row.

| Evidence file | SHA-256 |
|---|---|
| `dynamic-matrix.jsonl` | `ce96534ddd45608ffea170a315be0a5f7e1504a04bc76f823a130a0f93b430c1` |
| `dynamic-matrix.provenance.json` | `7087f866b1ea9ab3ae8cc8af7e0b636e3eeb0891d905e5f8ed4efa0822c36c64` |
| `dynamic-summary.json` | `b542e77613bb6b3762b61a58fb1945312bde6139994d4e094572652654570c11` |
| `dynamic-checks.json` | `3576428a032fe8fcaefd7eac4789e694c1411cbbf8a0acee402ad5374e1c8703` |
| `dynamic-checks-compile-failure.json` | `c96c91007538bd7cbb995b99aab85b25051307c6df0a701444d425dd5ae3244d` |

## 2. What a measured unit contains

One unit performs one requested mutation, one native-key read (possibly a
miss), and one column query. The mutation may itself query a column for
feedback. A `point=100` case is therefore point assignments **with the same
read obligations**, not an isolated raw-store benchmark. `point=20,churn=30`
leaves approximately 50% feedback; `churn=70` leaves approximately 10%; the
actual per-trace request counts are retained. Churn includes insertion,
removal and relabeling. Native allocation and removed-payload consumption
occur inside timed operations.

Both variants already use row tags and preserve native payload addresses.
The eager control maintains logical column sums and visits only current odd
columns of the changed row. The factored variant maintains residual column
sums, the global tag image, and current parity exceptions. It pays for
exception traversal on column reads. The measured benefit concerns that
maintenance/read tradeoff; it is not a comparison against mandatory traversal
of all raw values or payloads.

Topology churn is deliberately bounded by the declared pool and anchor
construction. The initial degree is not a dynamic degree guarantee. For the
64-by-256, initial-degree-one, 20/30 family, the observed maximum degree across
all throughput and latency traces is **11**, and maximum total exception
membership is **636**. For 20/70 it is also degree **11**, with maximum total
membership **643**. These quantities describe the retained traces; they do
not bound arbitrary application topology.

## 3. Complete throughput comparison

All timings below are ns per measured unit. Each variant has five runs.
`E/F` means eager time divided by factored time, so a ratio above one favors
factored. A ratio of group medians and a median of seed-paired ratios are
different statistics; both are reported. Displayed decimal values are rounded
from the exact integer `elapsed_ns / operations` fractions in the evidence.

| Rows × columns; initial degree; point/churn % | Eager median [min, max] | Factored median [min, max] | Ratio of medians E/F | Paired E/F median [min, max] |
|---|---:|---:|---:|---:|
| 64 × 64; 0; 20/30 | 153.238403 [142.758057, 192.563354] | 73.285034 [66.605469, 91.936340] | 2.090992 | 1.947984 [1.601034, 2.891104] |
| 64 × 64; 1; 20/30 | 139.085022 [133.826355, 277.237976] | 80.996460 [67.692200, 90.371887] | 1.717174 | 1.918011 [1.533915, 4.095568] |
| 64 × 256; 1; 20/30 | 368.381531 [334.551880, 436.858032] | 92.132996 [86.288147, 105.724121] | 3.998367 | 4.269202 [3.164386, 4.741602] |
| 64 × 256; 8; 20/30 | 387.181030 [334.803101, 431.257324] | 109.534729 [93.220459, 479.733765] | 3.534779 | 3.302119 [0.807075, 4.626209] |
| 64 × 256; 64; 20/30 | 94.755310 [87.517273, 129.526794] | 379.913818 [340.235596, 588.720032] | 0.249413 | 0.251906 [0.160951, 0.340937] |
| 64 × 256; 1; 100/0 | 46.461182 [43.187378, 59.929626] | 67.053406 [56.067505, 72.775330] | 0.692898 | 0.720374 [0.644513, 1.068883] |
| 64 × 256; 1; 20/70 | 223.118164 [201.201172, 259.979736] | 111.279297 [98.468750, 149.669556] | 2.005029 | 1.830913 [1.546353, 2.336281] |
| 64 × 256; 1; 20/0 | 402.876770 [330.487122, 636.708496] | 46.539185 [41.367310, 48.865112] | 8.656722 | 8.656722 [7.714770, 13.029920] |

The degree-one 20/30 comparison favors factored in all five paired traces,
with an approximately fourfold ratio of medians. The degree-eight family has
one **adverse** pair, seed 23: eager 387.181030 versus factored 479.733765
ns/unit. Its favorable median does not imply every retained run won.

The degree-64 control reverses the result in all five pairs: factored is
**4.009420 times slower by group medians**. Here the initial true interaction
parity is zero, whereas the chosen complete-grid reference gives an exception
at every one of the 16,384 incidence cells. Churn later creates sparse true
parity. This is a concrete failure of the selected representation and query
evaluator, not a theorem that dense incidence or full rank intrinsically
requires expensive queries.

The 100/0 point-assignment control also disfavors factored by group medians:
**1.443214 times slower**. Four of five seed pairs favor eager; one reverses.
The 20/70 family remains faster by throughput medians but the benefit is
smaller than 20/30, and factored's observed median rises from 92.132996 to
111.279297 ns/unit. The no-churn 20/0 family gives the largest favorable
median ratio, 8.656722, while testing a more restrictive, static topology.
It must not stand in for the dynamic result.

Setup is measured separately. For the principal degree-one 20/30 family,
setup medians are eager **2,421,132 ns** and factored **1,807,024 ns**; for the
degree-64 control they are **4,382,007 ns** and **4,817,122 ns**, respectively.
These timings include constructing each representation from existing inputs,
including the factored empty-map exception initialization. Input generation,
expected-state construction and whole-state destruction are outside setup
and operation timings.

## 4. Latency quantiles and adverse maxima

The table reports the median of each of three **per-run quantiles**, followed
by its full observed range in brackets. The last column is the median of the
three per-run maxima, also followed by their range. All units are ns. These
are not pooled percentiles, confidence intervals or a tail-latency guarantee.

| Initial degree; point/churn %; variant | P50 median [range] | P95 median [range] | P99 median [range] | P99.9 median [range] | Run maximum median [range] |
|---|---:|---:|---:|---:|---:|
| 1; 20/30; eager | 474 [463, 481] | 760 [751, 792] | 907 [859, 932] | 16,082 [15,831, 17,373] | 352,204 [278,963, 509,879] |
| 1; 20/30; factored | 111 [110, 114] | 192 [187, 196] | 230 [223, 232] | 360 [339, 392] | 94,655 [83,804, 124,952] |
| 64; 20/30; eager | 135 [127, 143] | 245 [214, 246] | 320 [274, 344] | 605 [405, 674] | 1,188,847 [82,369, 2,306,971] |
| 64; 20/30; factored | 357 [352, 380] | 475 [450, 481] | 570 [553, 588] | 3,099 [992, 3,610] | 367,141 [143,805, 373,230] |
| 1; 100/0; eager | 86 [86, 91] | 127 [127, 134] | 167 [162, 178] | 282 [252, 296] | 131,115 [112,455, 1,795,092] |
| 1; 100/0; factored | 87 [83, 99] | 127 [121, 148] | 154 [136, 208] | 250 [187, 731] | 688,395 [73,459, 2,387,863] |
| 1; 20/70; eager | 243 [232, 261] | 798 [720, 811] | 967 [873, 1,013] | 4,075 [2,697, 36,027] | 170,141 [156,525, 537,896] |
| 1; 20/70; factored | 146 [141, 155] | 210 [206, 238] | 247 [246, 325] | 443 [407, 1,756] | 384,071 [282,529, 968,968] |

The principal 20/30 degree-one trace has lower retained factored quantiles
and maxima. The degree-64 control has worse factored central and P99.9
quantiles, despite its smaller observed largest sample. In the point-only
control, nearly equal median P50/P95 and slightly favorable median upper
quantiles coexist with a **larger factored worst sample**:
2,387,863 ns versus eager 1,795,092 ns. Its factored median run maximum is
688,395 ns versus eager 131,115 ns. The 20/70 churn control likewise has a
larger factored worst sample, **968,968 ns versus 537,896 ns**, and larger
median run maximum, **384,071 ns versus 170,141 ns**, despite favorable
median P50 through P99.9. These adverse maxima must accompany any tail claims.

The evidence stores counts and per-run quantiles, not the complete individual
latency sample vectors. I independently verified their aggregation and
monotone ordering, and inspected the source's nearest-rank indexing
`ceil(n*q)-1`; I cannot reconstruct each quantile from unretained raw samples.
Timer-heavy latency mode is separate from throughput mode and must not be
substituted for its ns/unit figures.

## 5. Limits and admissible conclusion

The process was pinned to logical CPU 0, with before/after recorded affinity
matching. Physical exclusivity was explicitly false. The matrix references
the earlier retained failed hardware-cycle probe, whose receipt hash matches;
**no new PMU measurement** was made in this campaign. Cycle, cache-miss,
allocator-call and BTree-node-byte fields are null in every row. Large samples
cannot be attributed causally to the algorithm, cache behavior or scheduling
from these records. The small repeat counts and shared-host observations do
not supply statistical confidence bounds.

The measured state contains full exact keys, boxed native payloads and
arbitrary dense numeric metadata; current membership changes are real. The
four retained tests cover a literal-map oracle, empty-map/base cancellation,
distinct-key parity cancellation, stable payload addresses and exact drops.
The measurement oracle is the previously checked eager implementation, with
per-operation digests and complete final key/label/value/payload/column
comparison. Pair matching strengthens consistency but does not turn the two
related implementations into a new independent formal correctness proof.

Map capacities, value sizes, vector capacities and parity memberships are
real structural observations, but exclude BTree node slack, hash control
bytes, allocator overhead and simultaneously live expected/input states.
They do not establish an end-to-end memory reduction. Fixed row/column label
universes, bounded topology churn, GF(2) word metadata and sequential
borrowing remain assumptions; arbitrary native-value algebra, general TTL,
concurrent publication and durable transactions are not implemented here.

The justified conclusion is narrower than universal elimination of
maintenance: **current interaction structure can permit removal of repeated
column-cache writes in a dense native-key state while retaining local key
edits, but the selected reference and decoder can become substantially worse
when exception query support is large or feedback maintenance is absent.**
Both directions are present in the unchanged, fully retained fixed matrix.
