# Session E: FLAT cosine query norm candidate

## Frozen parent and scope

Parent: `1395340ae7d4c9235f27a489a42c68c9feec4766`.

Parent tree: `1560c8fd012ad41a0f1f6000dc2d154400af66f4`.

Independent branch: `research/pr158-session-e-cosine-norm-20261211`.

This candidate starts from the exact KNN borrowed-candidate/prefix-selection
source. It does not include E's JSON selector, Vector row reuse, refresh,
boxed vector-field, capability, or TTL fixture candidates. It is not a
measurement against the newest integrated PR source.

The sole production change is to reuse one positive finite cosine query
norm across the FLAT points visited by a query. The original
`Metric::distance` body remains intact as the exceptional-input fallback
and the reference used by tests.

## Data and arithmetic contract

A local `Option<QueryNorm>` is empty at entry to the FLAT branch. The first
included document that has the requested vector field initializes it.
No matching points means no query-norm scan. It holds a single f32 or f64
scalar, or a Legacy marker. Query and document coordinates remain borrowed
and unchanged. There is no buffer, heap allocation, shared cache, stored
field, persisted value, or new index-budget charge.

The helper immediately delegates L2 and IP to the original distance method.
Cosine keeps these existing operations:

| Precision | Query norm | Per-coordinate operation |
|---|---|---|
| Float64 | f64 square/sum/sqrt | f64 division, multiplication, original ordered sum |
| Float32 | cast coordinate to f32, widen to f64 for square/sum/sqrt, cast norm to f32 | f32 division/multiply/sum, result widened to f64 |
| Float16 | f32 square/sum/sqrt | f32 division, f16 round-trip, f32 multiply/sum |
| BFloat16 | f32 square/sum/sqrt | f32 division, bf16 round-trip, f32 multiply/sum |
| Int8 / Uint8 | f32 square/sum/sqrt | original f32 division/multiply/sum |

The document norm is still computed for every point. Query normalization
division and any half-precision rounding remain inside the same point
coordinate loop. There is no reciprocal multiplication, reassociation,
FMA, SIMD, fastmath, or unsafe code.

A zero, infinite or NaN query norm selects Legacy. Every distance then uses
the unchanged original method. That first exceptional point pays one extra
norm computation before fallback; this is an explicit potential negative
cost, not an unmeasured improvement. For ordinary finite queries, document
zero/nonfinite handling still follows the original norm and coordinate
expressions and must satisfy the bitwise tests.

## Query and ownership contract

The two replaced calls are the first FLAT point of each document and the
later points of JSON multi-vector documents. Document minima still use
`total_cmp`. Radius filtering, distance/sequence/physical-key tie order,
prefix selection, final ordering, and score calculation are untouched.

All existing deadline checks stay in place: the document and additional
point loops, output construction and final check. Lazy initialization occurs
where the first original distance would have been computed, after the same
preceding checks. The maximum supported dimension remains 65,536.

HNSW/Vamana use `Point::new` and `Point::distance`, not this metric method.
Their query preparation, quantization, candidate windows, training buffer,
graph update/prune, and deadlines are unchanged. Re-preparing graph queries
during filter-window growth is a different potential experiment.

No storage, update, refresh, memory ownership, index format, WAL, checkpoint,
RDB, lock, or concurrency mechanism changes. Each caller owns its local norm
state for one query; no state crosses calls.

## New semantic oracles (not yet executed)

The new `src/native/search/cosine_query_tests.rs` contains five tests:

1. Direct `to_bits()` equality against the untouched original metric for
   all six precisions, dimensions 1/2/3/7/17, ordinary and half/bfloat-neighbor
   values, both zero signs, subnormals, norm overflow/underflow, signed
   infinity and signed NaN payloads. Forward then reverse row visits check
   that exceptional document rows do not contaminate later distances.
2. Direct bit equality at dimensions 31/65/65,536 for cosine, L2 and IP;
   L2/IP additionally leave the cosine preparation state empty.
3. Full document results for Hash and JSON across all six precisions:
   multi-vector minima, filters, radii including NaN/infinity, zero and
   near-N result counts, equal sequence/key ties, updates, deletion and
   reinsertion. The reference scans documents with the original distance
   method and performs a complete sort, then compares identity, sequence
   and distance bits.
4. Full Hash result ordering with zero, nonfinite and extreme coordinates
   under all four floating-point precisions.
5. Empty index, absent vector fields, filtering to no points, count zero,
   exact invalid-blob error, and exact expired-deadline error.

The preexisting `vector_selection_tests.rs` remains unchanged, including its
FLAT full-sort and graph candidate-window oracles. The new reference never
calls `distance_with_query_norm`.

These assertions intentionally fail on changed distance bits or total
ordering, including NaN-related changes. They do not replace actual
same-source testing across build profiles and supported platforms.

## Validation and adoption boundary

Only source inspection, direct installed Rustfmt and Git whitespace checks
have been performed locally. No Rust compilation, test execution, service,
performance run or resource-heavy work has been run for this candidate.
The sparse source manifest updates only the changed/new paths and preserves
all entries for files absent from this checkout.

Required next evidence is the actual compiled semantic suite, followed by
a frozen same-feature/same-profile A/A and A/B comparison. Include singleton,
empty/highly filtered, low/high-dimensional Hash/JSON cosine cases; L2/IP,
plain KV, and updates/refresh controls; Native, EmbeddedCommands, TCP and
cross-node result checks. Full graph and persistence controls remain
necessary when integrating with A's final feature set.

The helper adds dispatch/code and one per-query state value even where the
arithmetic saving is small. Ordinary-path/code-layout effects and the first
exceptional-query extra scan are counterexample targets. No throughput,
P99, CPU, memory reduction or adoption recommendation is claimed yet.
