# Session E: prepare FLAT cosine query coordinates in place

## Exact parent and independent scope

Parent: `5699fc94e7710cb2545d1ae94d2f4383583ff3f3`.

Parent tree: `d05e67f35b9c7b5ce5c1282b85b9b94fae2ecf79`.

Branch: `research/pr158-session-e-cosine-inplace-20261211`.

This is a separate follow-up to the scalar query-norm candidate. It retains
that parent's KNN prefix selection and contains no JSON selector, row-reuse,
refresh, boxed-field, service capability, or TTL fixture candidates. The
running scalar-norm source and its frozen research harness are unchanged.
This proposal was selected from the arithmetic and ownership of the source,
before any scalar-norm performance outcome was available to this work.

The new hypothesis is bounded: the query norm and each rounded normalized
query coordinate are invariant across every FLAT point visited by one
query. The already decoded query owns a `Vec<f64>`, so those coordinates can
replace its contents once without allocating a second vector.

## Ownership and preparation

Only the FLAT branch moves the decoded query into a mutable local binding.
The graph branch still receives the original immutable query. A local
`Option<QueryNormalization>` starts empty. The first included document with
the requested vector field supplies the first point and initializes it.
Empty, missing-field and fully filtered scans do not normalize anything.
Query-blob validation and decoding still happen before either branch.

For a positive finite query norm, preparation divides each original query
coordinate by that norm, applies the original precision-specific rounding,
and writes the result into the same slice. The state then records Float32
or Float64 preparation; no norm or new buffer is needed for later points.
The helper accepts a mutable slice, cannot resize the Vec, and contains no
allocation or unsafe operation. Its only writable data are this query's
owned coordinates and local preparation state. Indexed document rows
remain borrowed and unchanged.

A zero, infinite or NaN query norm selects Legacy before any coordinate
write. Every distance for that query uses the byte-identical original
`Metric::distance` function and the original query coordinates. The norm
candidate's one extra initial exceptional-query norm scan is retained.

L2 and IP immediately use the original metric, leaving both coordinates
and preparation state unchanged. The helper is private; both production
calls use the same fixed metric and precision for one query. Prepared
coordinates and state never cross a query boundary or enter an index,
snapshot, graph, shared cache, or persisted record.

## Floating-point contract

The original `Metric::distance` body remains unchanged as the fallback
and independent reference. This change moves invariant divisions and
rounding; it introduces no reciprocal multiplication, reassociation, FMA,
SIMD, fastmath, or new conversion policy.

| Precision | Query norm | Stored prepared coordinate |
|---|---|---|
| Float64 | Original f64 square/sum/sqrt | Original f64 coordinate divided by the norm |
| Float32 | Original f32 coordinates widened for f64 square/sum/sqrt, norm cast to f32 | Original f32 division result widened exactly to f64 |
| Float16 | Original f32 square/sum/sqrt | Original f32 division and f16 round-trip, widened exactly to f64 |
| BFloat16 | Original f32 square/sum/sqrt | Original f32 division and bf16 round-trip, widened exactly to f64 |
| Int8 / Uint8 | Original f32 square/sum/sqrt | Original f32 division result widened exactly to f64 |

For every non-Float64 precision, each prepared value is already an f32
result before widening. Casting that stored f64 back to f32 in the distance
loop recovers that result, including the sign of zero. In particular, the
division is performed in f32 before widening; performing an f64 division
and then casting would be a different algorithm and is not used.

Each point still computes its own row norm. Each coordinate still divides
and rounds the row operand, multiplies query operand by row operand, and
participates in the same ordered sum and final subtraction. Row zero,
infinite or NaN norms do not trigger a fallback after query preparation:
falling back then would incorrectly normalize the already modified query.
Their arithmetic remains in the same explicit row path. Actual compiled
bitwise checks, including NaN sign/payload, remain required; source-level
arithmetic reasoning alone does not establish a compiler-profile result.

## Cost and counterexamples

Let D be the dimension and P the number of included vector points, including
all points of JSON multi-vector documents. For a positive finite query
norm and P greater than zero, the parent performs P times D query divisions
and precision roundings after computing one query norm. This candidate
performs D such operations, but adds one D-element traversal and D writes.
It also widens each prepared f32 value once for storage; the point loops
still cast those stored values back to f32.

The intended saving is therefore (P minus 1) times D repeated query
divisions and half/bfloat roundings. The total scan remains O(P times D),
because row norms, products and reductions remain. Additional workspace is
constant beyond the existing decoded O(D) query vector. No measured CPU,
throughput, tail latency, memory or code-size benefit is claimed.

For a singleton point, the number of query divisions is unchanged and the
extra traversal and writes are a concrete negative-cost target. Low
dimensions, heavily filtered queries, empty scans, exceptional queries,
ordinary KV/L2/IP operations, and code-layout effects must remain controls.
Multiple points per document change P, not the document-minimum semantics.

All preexisting deadline checks remain at exactly the same control-flow
locations. The first eligible point now includes the extra normalization
pass before reaching the next existing check. The maximum dimension is
still 65,536; the added work must be assessed at that boundary rather than
described as a new deadline guarantee.

Document minima, radius filtering, distance/sequence/key ordering, prefix
selection, scores and results are unchanged. There are no changes to
updates, refresh, storage formats, WAL, checkpoints, RDB, locking or
concurrency. Those unchanged mechanisms still require integration checks
on A's eventual combined source; this source-only proposal is not new
persistence or cross-node evidence.

## Retained and added semantic checks

The five existing `cosine_query_tests` names and their semantic scope are
retained. The two direct-metric tests now keep an unmodified original query
for every reference call and a separate mutable candidate query across all
forward/reverse/repeated rows. Legacy fallback also asserts that original
coordinate bits survive; L2/IP assert both no preparation and no mutation.
The full-sort Hash/JSON update, nonfinite-result and empty/error/deadline
oracles are unchanged. The preexisting `vector_selection_tests.rs`,
including its graph oracle, is byte-identical to the parent.

A sixth test, `flat_cosine_preparation_reuses_query_allocation_once`, checks
all six precisions. A finite query starts with a zero-norm row, then visits
finite, infinite and NaN rows before repeating a finite row. Every result
is compared by `to_bits()` with the original metric on the original query.
The test requires the query to change once, preserve zero sign, retain the
same pointer/length/capacity, and keep the prepared coordinate bits stable
across subsequent rows. Buffer identity checks prove reuse of that buffer;
they are not a global allocator-event measurement.

## Validation and adoption status

Only source review, the directly installed Rustfmt, Git whitespace checks,
and static parent-identity/manifest checks have been performed locally.
No Rust compilation, product test, service, benchmark, or other workload
has run for this candidate. The sparse manifest update changes only the two
source/test records and this new README; entries for absent files remain
intact. The work stops at a local commit for independent review.

Required next evidence is actual product CI, all six cosine tests and the
unchanged vector-selection tests under the intended optimized arithmetic
profile, and a separately frozen same-feature A/A and A/B comparison. The
existing scalar-norm study is evidence about its own source pair only.
Its results must not be relabeled as this candidate's measurements. Keep
singleton/exceptional and ordinary-operation counterexamples visible,
and do not change NaN-bit expectations if an optimized test fails.
