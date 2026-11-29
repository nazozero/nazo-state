# Native current-incidence boundary witness

Status: new source awaiting its own frozen validation and measurement
receipts. This crate adds one candidate after R5. It neither edits nor
replays the old dynamic or scalar experiments. Rust is pinned to **1.100.0**,
Edition **2024**. The only dependency is the unchanged local `../dynamic`
crate, providing the public native interface, eager/reference peers,
payload/operation types and deterministic trace. No external packages or
unsafe code are used.

## One fixed mathematical representation

For row labels 0..a, choose the heap tree once: parent(v)=(v-1)/2 for
v>0, children 2v+1 and 2v+2 when present. Keep actual native incidence H
in the derivative coordinates

    d[h,root]=H[h,root],
    d[h,v]=H[h,v] XOR H[h,parent(v)].

Keep subtree sums z[v]=XOR_(j in subtree(v)) p[j]. Then

    column(h)=residual_sum[h] XOR XOR_(v:d[h,v]=1) z[v].

An incidence cell change toggles d at that node and at most two children.
Changing row tag p[j] repairs z at j and its ancestors. Membership churn
does not change the tree. The current nonzero derivative entries live in
one BTreeSet per column, with no threshold, basis search, dense fallback,
reference reset or update history. See
`../theory/INCIDENCE-COORDINATES.md` for the proof, exact support accounting,
conversion/discovery obstruction, and the unimplemented path/Fenwick
comparison.

The separate p vector is a charged locality cache. In principle
p[v]=z[v] XOR z[left(v)] XOR z[right(v)], but this witness keeps the same
single-tag native query path as its peers. The candidate pays for both p
and z arrays and for all ancestor writes. Query cost is proportional to
the current boundary count. Irregular incidence can make that count large.

Numeric words are **64 independent GF(2) lanes**; arbitrary native V is an
unrelated owned payload, not an algebra element. Boundary parity is not
key cardinality. The complete HashMap with full u64 equality is authoritative.
All variants use `BuildHasherDefault<DefaultHasher>` and the same Entry
field types and Box payload ownership. This deterministic hash policy is an
experimental matching control, not a randomized hash-DoS guarantee.

Insert uses r=value XOR p[row], remove repairs its residual column and
incidence, and relabel compensates old/new tags while preserving the exact
value and Box. Duplicate/missing error paths do not change caches. Point
set changes one residual and its column sum. Bulk feedback reads one old
column, computes bias XOR(mask AND column), then changes its destination
tag and ancestor sums. All operations are sequential. There is no new
concurrent transaction, durable publication or TTL engine implementation.

## Executable interface and controls

```text
nazo-state-issue24-boundary throughput|latency VARIANT ROWS COLS FAMILY PARAM OPS POINT_PERCENT CHURN_PERCENT SEED
```

Exactly three variants share the same native trace:

| Variant | Implementation |
| --- | --- |
| `boundary-eager` | Unchanged dynamic Eager: row tags, actual column sums, actual affected odd columns per row |
| `boundary-reference` | Unchanged dynamic Factored: fixed H0=J, current explicit exceptions, one total-tag image |
| `boundary-tree` | New fixed-tree derivatives of current H with subtree tag sums |

Families describe **initial incidence**, not a permanent topology promise:

| FAMILY | PARAM | Initial H |
| --- | --- | --- |
| `grid` | extra-cell degree 0..ROWS | Existing complete grid plus that many cyclic extra cells per column; degree 0 gives J, full degree gives 0 |
| `subtree` | root label 0..ROWS-1 | The same supplied tree subtree in every column; exactly one initial boundary per column |
| `interval` | width 0..ROWS | A cyclic contiguous interval of that width starting at column modulo ROWS; tree sensitivity is intentional |
| `irregular` | density percent 0..100 | One seeded pseudo-random draw per incidence bit; no low-boundary promise |

Every family keeps one native key at every row/column cell, with a second
key where parity requires it. Thus H=0 can coexist with a fully populated
map containing two distinct keys per cell. Numeric values are seeded full
u64 words. Shape generation is outside measured setup; constructing every
native record, Box and candidate membership structure is inside setup.

The unchanged trace has POINT_PERCENT set requests, CHURN_PERCENT
insert/remove/relabel requests, and the remaining feedback requests, each
as a seeded probability. Exact realized counts are emitted. Every request
also performs one exact-key read (possibly missing) and one column query;
the reported unit is this whole operation. Insert allocates the payload;
remove consumes and drops the returned Box inside timing. Churn uses the
original bounded pool `(rows*columns/16).clamp(32,512)` and at most 64
baseline relabel anchors. Those restrictions limit current drift and must
not be described as arbitrary unbounded adversarial topology performance.

## Validation and observation boundaries

Three new tests cover:

1. Dense values and mixed point/churn/feedback histories over five shapes,
   compared operation-by-operation with an independent literal key/value
   map. Full state, all columns and derivatives reconstructed directly
   from actual incidence are checked periodically and finally.
2. Exact boundary counts for constant, zero and one-subtree incidence;
   nonzero tags, complete deletion, reinsertion and duplicate/missing paths.
3. Non-Clone payload address preservation through map growth, relabel and
   removal, and exactly 99 drops including rejected/reinserted objects.

No old crate tests are replayed by a boundary-only Cargo test command.
Compilation/tests must wait for the parent-controlled source freeze. This
README is not a test-success receipt.

The timing harness computes expected results with the source-validated
eager peer outside timing, uses a fresh warmup of at most 1,024 operations,
then measures a newly constructed state. Every operation return enters a
checksum; all final sorted keys, labels, values, payload IDs and columns
are compared. Topology statistics come from separate raw current H bits,
with local child/parent comparisons, outside timing. Initial/final
candidate index sizes are checked against those independent counts.

JSON includes matching shape/trace inputs, exact request counts,
initial/maximum/final current incidence and tree-boundary counts, checksum,
final checksum, setup/runtime and optional clocked latency quantiles.
`start/end_parity_members` is representation-specific: actual odd incidence
for eager, H XOR J exceptions for reference, or tree derivatives for tree.
Per-column maximum means the candidate's corresponding indexing direction
as exposed by its existing Stats type; eager is per row. Cross-variant
matching must use the independent `*_boundary_*` / `*_incidence_*` fields,
not these representation-specific sizes.

Input records, expected state, trace, topology bits and latency sample buffer
remain resident. Candidate construction is setup; full teardown is excluded.
HashMap capacity, entry type bytes and vector capacities are reported, but
BTree node/control/allocator overhead is unknown. There is no RSS/PSS claim,
allocator census, PMU measurement or physical CPU exclusivity claim.
Latency includes its clock instrumentation. A finite matrix and binary/source
hash checks are separate parent-managed artifacts; no performance evidence
is asserted until those new receipts exist.
