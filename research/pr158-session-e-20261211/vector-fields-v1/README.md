# Sorted vector-field table v1 — unaccepted source candidate

Base: `3207c15d75d926846fde6d3e368d4de81a4dca3d`. This independent candidate
changes only the private document vector-field container and its accesses and
statistics. Coordinates remain `Arc<[f64]>`; arithmetic, selection, graph algorithms,
admission charges, projection and persistence bytes are unchanged. No commit,
full core compilation, functional test, throughput or RSS/PSS result is claimed.

`production-and-tests.patch` includes both changed production files and the new
unit-test module. `source-manifest.json` freezes their hashes. The new tests are
source only: 0/1/2/8/9/11/12/17/64/1024 vector fields, sparse schema IDs, reverse
HASH insertion, JSON multi-point rows, legacy and captured projections, unchanged
admission charges, geometry warning prefixes, conversion-error precedence, and
updates/deletion/reinsertion for FLAT/HNSW/Vamana. Maximum geometry tests use
1023 vector fields plus one geometry field to respect the 1024-field schema bound.

## Observed allocation/layout probe

The standalone std-only observer ran under Rust 1.100.0 with nice 19. Successful
compilation took 0.118 seconds and execution 0.00394 seconds; these are gate wall
times, not constructor performance samples. Both container headers are 24 bytes.
The probe shares a preallocated coordinate Arc, so it isolates container requests.
It does not measure allocator usable size, actual realloc transient memory, RSS,
PSS, process CPU, or complete SearchIndex memory. All 30 paired observations,
including duplicate boundary iterations, are retained in
`../vector-fields-layout-v2/observations.jsonl`.

| Fields | BTree build live requested bytes | Vec build live requested bytes | Vec capacity |
| --- | ---: | ---: | ---: |
| 0 | 0 | 0 | 0 |
| 1 | 280 | 96 | 4 |
| 2 | 280 | 96 | 4 |
| 8 | 280 | 192 | 8 |
| 9 | 280 | 384 | 16 |
| 11 | 280 | 384 | 16 |
| 12 | 936 | 384 | 16 |
| 17 | 936 | 768 | 32 |
| 64 | 2896 | 1536 | 64 |
| 1024 | 50280 | 24576 | 1024 |

The 9/11-field cases regress by 104 requested bytes. Retaining an empty prefix
is a stronger counterexample: after 1024 fields the old map retains 280 bytes
and Vec retains 24576 bytes; after 64 fields these are 280 and 1536. No shrink
was added to conceal this observation. Never inserting a vector remains zero
allocation in both containers. All observed containers release their tracked
storage on drop.

The first probe compile failed due to an unmatched format-string brace. Its
exact original source, stderr and receipt remain under `../vector-fields-layout-v1`.
The corrected source is `../vector_fields_layout.rs`; v2 has its exact source and
binary hashes. Formatting alone used rustfmt 1.11.0 from Rust 1.100.1 because the
pinned 1.100.0 minimal installation lacks rustfmt; compilation used 1.100.0.

## Review and integration boundaries

An independent source reviewer found no production blocker. Geometry warnings
retain the same earlier fields; graph ownership transfer leaves empty Arc markers,
and deleting a document still visits every marker to remove graph points.
Statistics now count Vec capacity instead of the old live-entry estimate, so
reported document bytes may increase while actual container allocation decreases.
This reporting change must not be presented as an RSS observation.

The separate KNN selection candidate has a test oracle that calls
`document.vectors.get(&field)`. When integrating both candidates, that test must
use `document.vector(field)`; it is deliberately not included in this patch.

A separate Box-finalization comparison is being prepared after these adverse
observations. It does not modify or retroactively qualify this v1 source.
