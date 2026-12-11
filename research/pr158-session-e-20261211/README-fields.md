# Public end-to-end field-storage driver

`field_driver.rs` prepares a common public-API driver for the boxed vector-field
candidate `691a6d3d994041728e4b0f8ba3968b62448ce457` and its frozen parent. It uses
`ByteStore`, `Native`, an actual committed Search catalog, and `SearchIndex`.
There is no access to private vector containers or allocation/statistics fields.
The same driver source must be linked against both exact frozen libraries.

This checkpoint has **not been compiled or run**. Static formatting and API
review are preparation, not correctness or performance evidence. The existing
drivers, build helper, runner, CI workflow and production source are unchanged.

## Interface and limits

```text
field_driver query|refresh|rebuild n dim fields hash|json duration_ms
```

`fields` counts vector fields. Every schema also contains one indexed TAG `id`.
All field counts from 0 through 1023 are accepted, including the planned
0 / 1 / 2 / 9 / 11 / 64 / 1023 boundary controls. Zero vector fields is a legal
TAG-only index, not an empty schema. The maximum schema size is 1024 fields.

Driver input limits are `1 <= n <= 4096`, `1 <= dim <= 256`, and
`1 <= duration_ms <= 60000`. There is also an explicit aggregate construction
limit of 8,388,608 coordinates, counting both JSON vectors. These protect this
standalone tool's input and temporary allocations. They do not change any
product limit. A product memory/admission error remains an error and is emitted
to stderr; the driver does not silently shrink the fixture or substitute a case.

The driver emits exactly three newline-delimited JSON events:

1. `ready`: catalog/source/index construction and finite correctness preflight
   completed; seed work, model identity, workload and memory scopes are recorded.
2. After one stdin line, `measured`: one or more whole operations completed;
   elapsed wall time, operation/work counts and bounded histogram are recorded.
3. After a second stdin line, `done`: the complete source/field/document model
   was revalidated. A nonzero exit or absent verified `done` is a failed run.

Both barriers reject EOF. The external runner must keep and inspect all three
events, stdout, stderr and exit status. All failures propagate without retry,
data substitution or a successful-looking completion. A future runner entry
can use arguments `[mode, n, dim, fields, source]` and append duration as the
sixth argument. This file does not install that entry or alter existing drivers.

## Three separate controls

| Mode | One measured operation | Intended interpretation |
|---|---|---|
| `query` | Query the next vector field with `K=min(n,16)` and validate every hit; with zero vector fields, perform an exact TAG query for the next document | Independent query control after a fully populated index |
| `refresh` | Flip the next document's phase; write its entire real HASH/JSON source; refresh the index; fully reread that source; query global top-K, then the changed document through exact TAG-filtered KNN, then verify the retired TAG is absent | Sustained real update/refresh/query path, including the mutation and validation costs |
| `rebuild` | Drop the entire active `SearchIndex`; create a fresh instance from a cloned schema; refresh from the unchanged real committed catalog/projections; execute one verified query | Whole in-process index reconstruction control |

The zero-vector refresh control performs two exact TAG queries. It still changes
the indexed TAG and the stored source on every operation. HASH uses one
`hset_multiple` call per document write; JSON replaces the root with `json_set`.
No measured refresh is a `Keep` or a repeated identical write. The changed-doc
query covers updates outside the global first 16 results. Retired-TAG queries
check removal of the old indexed value.

`rebuild` does **not** claim to measure service `FT.DROP/CREATE`, catalog
recreation, WAL/checkpoint restore, restart recovery, or incremental refresh.
Only one `SearchIndex` is live while rebuilding; allocator-retained freed memory
remains in the measured process. No old index state is passed to the new index.

The timer is checked after each complete operation. A run may end partway
through a field round; the event reports field coverage and complete rounds.
Large-field/short-duration runs must not be described as uniformly measuring
every field. Finite preflight and postflight still verify every vector field
against every document, irrespective of measured-loop coverage.

## Independent exact model

The fixture uses FLAT, FLOAT64 and squared L2. This selects a numerically exact
shape control; it does not claim to characterize every precision or metric.
All coordinates, including non-leading dimensions, are nonzero binary fractions
with denominator 1024. Dimension zero is dominated by `4 * document_id`, with a
distinct `field / 1024` term and a phase fraction below one. Other dimensions
contain small axis/field/phase terms. The query also contains nonzero fractions.

The model sums integer squared differences first and divides by `2^20` only
once. At the declared input limits, the first-axis difference is less than
`2^24` integer units, the remaining squared terms add less than `2^29`, and the
total is below `2^49`. Every engine multiplication and partial sum is therefore
exact in FLOAT64. A bit mismatch is not dismissed as an accumulation tolerance.
The driver independently sorts model distances and rejects unexpected ties.
Lexical document order and insertion order deliberately oppose distance order.

HASH has one vector per field. JSON has two vectors per field; its field source
is `$.vNNNN[*]`. The nearest point switches from point 0 to point 1 as a
document's phase changes. The model takes the minimum of both point distances
and validates both projected arrays, including every coordinate's FLOAT64 bits.

Expected document sequences are generated from the ordered writes in the
single installed index. They are never copied from the index to form expected
results. Every result checks identity, display key, sequence, distance bits,
unranked score bits, document score bits, absence of payload/explanation, loader
failure state, the total projected-field count, the TAG value, and the selected
vector projection. Dialect 4 and explicit query optimization disable text
ranking for these vector/TAG contracts.

Before the ready barrier and after measurement, every source is checked through
public HASH/JSON reads, and a full `K=n` sorted query is checked for every vector
field. This covers each document/field pair and both JSON points, rather than
only documents in the measured top-K prefix. The first and last vector fields
also exercise `K=0` and `K>n`. TAG-only cases check both the current and absent
opposite-phase tag of each document. Refresh warmup performs two real changes;
query/rebuild warmup performs one complete operation. The measured loop includes
an independent full model scan/sort and validation on every query.

These checks target an independent end-to-end oracle. They are not a substitute
for the candidate's finite tests of malformed schemas, expiry, persistence,
other vector precisions/algorithms, commands, TCP, or cross-node behavior.

## Evidence and measurement scope

The fixed histogram has 7,424 `u64` buckets: exact nanoseconds below 256, followed
by 128 equal-width buckets per doubling. `histogram.nonzero_buckets` is the raw
`[bucket_index,count]` series expected by the existing native metric decoder;
bucket count and operation count must match. P50/P99 are lower/upper bucket
bounds, not exact observations or confidence intervals. The histogram is
allocated and touched before ready and never grows with operation count.

The event flags fewer than 10,000 completed operations as insufficient for this
study's stable-P99 comparisons. This threshold is a predeclared minimum, not a
statistical guarantee at or above 10,000. Small finite runs can verify the
protocol and model without becoming P99 evidence. In particular, a rebuild
case with few operations must not be advertised as a precise tail improvement.

The driver supplies elapsed time and counts. Throughput, CPU, RSS and PSS come
from the external runner. CPU and memory cover the complete driver process:
native storage, committed catalog/projections, active index, model, histogram,
temporary serialization/results and allocator-retained pages. No harness or
A/A cost is subtracted. The source-input byte counter has a separately declared
scope and is not an index-memory or RSS estimate.

Operation latency includes serialization/mutation when applicable, source
validation, independent model construction/sort, public queries, result
validation/digest, and temporary result destruction. Histogram updates and the
outer timer check are outside individual latency samples but inside elapsed
throughput. External ready-to-measured CPU also includes barrier/reporting cost.
The seed, refresh, rebuild and query counts remain separate in each event.

This driver provides independent query, sustained-update and reconstruction
controls. It does not establish an all-workload improvement. Any paired study
must retain the same frozen driver/source/feature/profile identities and A/A
validity rules, report these controls separately, and preserve failing data.
