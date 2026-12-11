# Sorted boxed vector-field table v2 — unaccepted source candidate

Base: `3207c15d75d926846fde6d3e368d4de81a4dca3d`. Branch:
`research/pr158-session-e-vector-fields-20261211`. This source checkpoint is
published for independent CI. No full core build, functional test execution,
throughput, constructor CPU or RSS/PSS acceptance is claimed at publication. The Vec v1 source/patch, four-arm probe and all adverse observations
remain unchanged in their earlier directories.

## Production scope

Only `src/native/search.rs` and `src/native/search/statistics.rs` change.
Document.vectors holds a sorted `Box<[(usize, Arc<[f64]>)]>`. parse_document
collects fields in a local Vec. The first nonempty field reserves exactly one
slot; later pushes use normal Vec growth. Projection column order is already
validated as strictly increasing. Geometry warnings retain the same earlier
field prefix on that local builder. Only after all remaining fallible metadata
charges and the existing final term processing does the successful return path
call into_boxed_slice. Failed conversions do not finalize or publish a prefix.

FLAT lookup uses binary_search_by_key. Graph refresh still moves each Arc into
the graph and leaves its empty presence marker in the boxed field sequence;
deleting the document still visits every retained field to remove graph points.
Neither the coordinate f64 arithmetic nor any query candidate selection changes.
Public APIs, admission-charge formulas, projection/WAL/catalog bytes and default
capabilities remain unchanged. No extra retained cache or dependency is introduced.

Statistics count the final box's len*entry size and use the existing actual
size_of(Document). Coordinate payload accounting is unchanged. The standalone
probe measures container headers (24 to 16 bytes), not the complete compiled
Document layout. A no-vector document allocates no field storage.

## Source tests and review

The four new tests are not yet compiled or executed. They cover 0/1/2/8/9/11/
12/17/64/1024 vector fields; sparse IDs and reverse HASH writes; JSON multi-point
rows; native-input and persisted-projection parsing; unchanged admission charges;
geometry warning prefixes; malformed vector precedence; and all three algorithms'
update/field removal/reinsertion/document deletion cycles. The geometry maximum
is 1023 vectors plus one shape within the 1024-field schema limit.

An old BTreeMap field table is reconstructed independently from each document's
persisted projection and queried through the prior full-sort/best-row procedure.
The lifecycle fixtures have at most four graph points and a window of 16; they
do not replace the existing general old-graph candidate oracle. A separate
coordinate-construction oracle checks exact result bits, identity and field order.

Vec v1 received independent static review. The Box changes have been inspected
for all append, prefix, error, graph-marker, removal and statistics uses. Rustfmt
and git diff --check pass. The complete core correctness gate remains pending.
The separate KNN oracle's document.vectors.get(&field) must become
Document::vector(field) when the two independent candidates are integrated.

## Five-arm allocation observation

`../vector_fields_box_lazy_layout.rs` is std-only. It ran under Rust 1.100.0 and
nice 19: compilation 0.18302 seconds, execution 0.00525 seconds, with one-second
outer bounds for each process. These are gate wall times, not performance samples.
Rustfmt 1.100.1 was used for formatting only because the 1.100.0 minimal install
has no rustfmt. Exact source/binary/result hashes and commands are in
`../vector-fields-box-lazy-layout-v1/receipt.json`.

The original BTreeMap, Vec, compacted Vec and ordinary boxed arms exactly match
the prior four-arm observations in every raw cell. The fifth arm adds the lazy
first-slot reserve. All 30 five-arm rows, including duplicate boundary iterations,
are retained; summary.json only selects distinct cells for reading.

| Full fields | Old BTree live | Lazy Box live | Lazy Box net peak | Lazy Box reallocations | Lazy Box cumulative requests |
| --- | ---: | ---: | ---: | ---: | ---: |
| 0 | 0 | 0 | 0 | 0 | 0 |
| 1 | 280 | 24 | 24 | 0 | 24 |
| 2 | 280 | 48 | 96 | 2 | 168 |
| 8 | 280 | 192 | 192 | 2 | 312 |
| 9 | 280 | 216 | 384 | 4 | 912 |
| 11 | 280 | 264 | 384 | 4 | 960 |
| 12 | 936 | 288 | 384 | 4 | 984 |
| 17 | 936 | 408 | 768 | 5 | 1872 |
| 64 | 2896 | 1536 | 1536 | 5 | 3000 |
| 1024 | 50280 | 24576 | 24576 | 9 | 49080 |

Nonempty lazy boxes have one initial allocation. Their field header is 16 bytes;
old map/Vec headers are 24. Zero fields remain zero tracked allocations.
The one-field lazy arm needs no growth or shrink realloc, versus one final shrink
for the ordinary boxed arm. Every observed count of at least two has one extra
growth realloc and 24 extra cumulative requested bytes versus ordinary boxing.
This cost is preserved and requires a real constructor/refresh benchmark.

The 9/11-field peak regression remains: 384 net requested bytes versus old 280,
despite smaller final allocations. The original Vec failed-prefix regression is
resolved for the final box: 1024 fields truncated to zero retain 280 bytes in the
old map, 24576 in Vec and zero in either boxed arm. Construction work and peak
remain visible; no favorable final-memory figure cancels them.

The observer excludes coordinate allocations, allocator usable size/overhead,
internal realloc overlap, other Search structures and OS RSS/PSS. Cumulative
requested bytes count full requests, not copies. Constructor CPU and whole-query
performance have not been measured. This evidence does not establish Pareto
acceptance or justify merging before the ordinary correctness and paired gates.

The header-size assertion is in a const block, following the parent's prior
Clippy assertions_on_constants counterexample on another candidate. The earlier
source/patch hashes are retained under before-constant-assert-adjustment. New
types and byte literals were statically reviewed for routine lints; Clippy itself
was not run here.

## Actual first CI and test-only follow-up

The first published source 691a6d3d994041728e4b0f8ba3968b62448ce457 ran
workflow 48762519406. Correctness stopped at Clippy
`chunks_exact_to_as_chunks` in the new JSON fixture, before tests executed.
The follow-up uses `as_chunks::<2>().0.iter()` with the same coordinates,
expected values and assertions. No production code changes. The original log
hash/excerpt and new test source hash are retained in
`../vector-fields-ci-followup-v1/receipt.json`; earlier v2 source manifests
continue to identify their original pre-follow-up versions.
