# Four-container finalization observation

This is a std-only allocation/layout probe and static data-flow review. The
production worktree remains the unaccepted sorted Vec v1. No Box production
implementation, full core build, constructor CPU benchmark, throughput experiment,
or RSS/PSS result is included.

The four arms are the old BTreeMap, current Vec, Vec followed by shrink_to_fit,
and Vec followed by into_boxed_slice. Each arm inserts the same increasing sparse
field IDs and cloned handles to one Arc allocated before observation. It then
retains the same prefix, performs finalization, and drops the container. All
30 paired four-arm rows are retained, including duplicate boundary iterations.
`summary.json` selects distinct cells without altering the raw file.

Compiler: Rust 1.100.0, nice 19, std only, O0, no debug info. Compilation took
0.22494 seconds and execution 0.00639 seconds. These durations only record the
small-job resource gate. The receipt contains exact commands, source/binary/data
hashes and times. Rustfmt 1.100.1 was used for formatting only.

## Observations

Container headers were BTreeMap=24, Vec=24, compacted Vec=24 and Box slice=16
bytes. All four arms performed zero tracked allocations for zero fields.
Compacted Vec and Box used identical allocation/reallocation requests in every
observed cell; Box saves another eight bytes in the owning field header.

| Full fields | BTree final bytes | Vec final bytes | Compact/Box final bytes | Box net request peak | Box reallocations | Box cumulative requested bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| 1 | 280 | 96 | 24 | 96 | 1 | 120 |
| 2 | 280 | 96 | 48 | 96 | 1 | 144 |
| 8 | 280 | 192 | 192 | 192 | 1 | 288 |
| 9 | 280 | 384 | 216 | 384 | 3 | 888 |
| 11 | 280 | 384 | 264 | 384 | 3 | 936 |
| 12 | 936 | 384 | 288 | 384 | 3 | 960 |
| 17 | 936 | 768 | 408 | 768 | 4 | 1848 |
| 64 | 2896 | 1536 | 1536 | 1536 | 4 | 2976 |
| 1024 | 50280 | 24576 | 24576 | 24576 | 8 | 49056 |

Every nonempty Vec-derived arm has one initial allocation. Reallocation counts
include growth and final shrink; finalization itself adds one realloc when a
nonempty retained length is smaller than capacity. Full 8/64/1024-field inputs
needed no final shrink. An empty retained prefix frees the builder allocation
without a nonempty final allocation.

The 9/11-field final-memory regressions disappear after compaction, but their
net requested construction peaks remain 384 bytes versus the old map's 280.
Cumulative requested bytes also grow substantially in these cells. This does
not prove a CPU regression or identify bytes actually copied: an allocator can
resize in place. Those costs require the matched real benchmark.

For 1024 fields retained down to zero, final live requests are BTree=280,
Vec=24576, compacted Vec=0, Box=0; Box's construction peak remains 24576.
For 64 fields retained down to zero the corresponding values are 280/1536/0/0.
All tracked container storage is released on drop.

The observer reports requested sizes and net outstanding requests. It excludes
allocator usable size, allocator overhead, internal realloc overlap, coordinate
payload/control blocks, other SearchIndex structures, RSS/PSS and process CPU.
It must not be interpreted as complete application memory or throughput evidence.

## Static production adaptation

Document vector fields are appended only in the two projection parse branches.
Projection::columns rejects non-increasing or duplicate schema field IDs. The
only removal during construction is the geometry-warning prefix retain, after
all field conversions. After parse returns, the field set never grows or
shrinks: graph refresh mutates each Arc into an empty presence marker, lookup
uses binary_search_by_key, and deletion visits all markers before dropping the
document. A boxed immutable-length field sequence therefore fits this lifecycle.

A future Box candidate can keep a local Vec builder in parse_document, initialize
the Document field with an empty boxed slice, perform both append paths and the
warning-prefix retain on the builder, and call into_boxed_slice only at the last
successful return point. In particular, finalization can follow remaining
fallible metadata budget charges so rejected documents do not pay an unnecessary
shrink. Vector conversion errors still return before any prefix publication.
The legacy f64 payload, Arc ownership, row order and admission charges stay the
same. Empty successful documents require no field allocation.

Lookup can keep the same binary-search helper on the boxed slice. Graph and
delete traversals should use explicit iter_mut()/iter() for clarity; graph
mem::take operates on the Arc, not on the box. Statistics would account for
len()*size_of(entry) rather than Vec capacity, while size_of(Document) includes
the actual owner header. Projection/WAL/catalog serialization does not change.
The exact complete Document size still needs a real core build; the standalone
probe only establishes the field-container layouts.

No production Box edit is made. v1 remains frozen under ../vector-fields-v1,
including its failed-prefix capacity counterexample and the original probe's
separately retained format-string compile failure.
