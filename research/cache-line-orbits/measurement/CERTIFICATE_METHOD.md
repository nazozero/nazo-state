# Regional certificate experiment: comparison and accounting

## Question and scope

The previous exact-word candidate omitted one identity bit from each key and
recovered it from the admitted physical permutation. This candidate instead
retains every full 64-bit key in the cell and encodes one region-level
stop/continue certificate in descriptor order, singleton position or an empty
cell's inactive word. Full key matching therefore does not require identity-bit
decoding. The certificate is consulted only after no matching key was found in
the region.

Pair-order implicit bits are prior art. Global hashed routing, the 75% nominal
occupancy budget, exact overflow counters and staged rehashing are inherited
experimental controls. This experiment tests a particular variable-occupancy
certificate representation and its physical cost; it does not establish global
original priority or a new hashing/routing algorithm.

The map owns native values in `Box<V>` and retains exact u64 keys in 64-byte
cells. It has the same sequential exact-key lookup/replace/remove/capacity
semantics as the WordMap comparison. It does not provide TTL, multi-key
transactions, concurrent publication, reclamation or durable commits. The
timed native value is 32 bytes and does not implement Clone.

## The five active comparisons

| CSV label | Role |
| --- | --- |
| `word_query` | The previous exact-word orbit with query-local identity decoding |
| `word_certificate` | Full keys and the embedded regional continuation certificate |
| `word_certificate_side` | Identical physical layouts and mutation work, but reads continuation from the side counter |
| `word_explicit` | The existing full-word fixture with direct key matching and explicit side-counter continuation |
| `hashbrown_boxed` | SwissTable exact-key baseline with stable boxed native values |

All hash-based structures use the same `DefaultHasher`, key universe and
operation traces. Boxed hashbrown replaces an existing value inside its Box,
avoiding an unrelated extra allocation on replacement. Actual directory
capacity and requested allocation bytes remain visible; equal semantic inputs
do not imply equal physical capacity or footprint.

### Same-layout side-counter control

`CertificateMap<..., false>` maintains the very same encoded certificate,
admitted occupancy, local moves and overflow transitions as
`CertificateMap<..., true>`. Only its query's continuation read is redirected to
the side counter. A differential test verifies equal cell words, occupancy,
stored values, counters and movement-accounting results throughout an update
history.

This is a causal read-path control. It answers whether reading the certificate
inside the already addressed cell helps compared with loading the counter from
its separate array, under the same layout and write policy. It deliberately
keeps otherwise unnecessary encoding work in the side variant to hold those
variables fixed. It is **not** the best possible explicit representation, and
beating it would not establish a net advantage over explicit metadata.

The separate `word_explicit` comparison supplies that existing full-word
control. It does not pay certificate-order maintenance, and its deletion-hole
and insertion-slot policies differ from the new cell family. The complete
algorithm tradeoff must therefore consider this control and hashbrown as well
as the causal same-layout comparison. Compiler code layout and scheduling can
still vary between monomorphized variants; neither control turns guest timing
into a PMU-level causal measurement.

## Selected-order rotation

The harness first constructs the **active** variant list from `--filter`, then
rotates that list by `round % active_count`. A filter selecting no variants is
rejected. Rotation is not performed over excluded variants: doing that could
leave the actual selected order unchanged across several rounds.

For the five active labels above, use five complete rounds:

```
--rounds 5 \
--filter word_query,word_certificate,word_certificate_side,word_explicit,hashbrown_boxed
```

Each selected structure then occupies each ordinal execution position exactly
once for each size. The first three orders were explicitly verified in the
release smoke test:

1. query, certificate, certificate-side, explicit, SwissTable;
2. certificate, certificate-side, explicit, SwissTable, query;
3. certificate-side, explicit, SwissTable, query, certificate.

Five-position rotation controls positional drift more directly than the old
filtered rotation. It does not enumerate all 5! orders or balance every possible
predecessor pair, and it does not remove allocator or host interference. The
formal run must retain all five raw rounds and its exact size/operation/CPU
command. A protocol description or a three-round smoke is not evidence that a
five-round performance run completed.

## The two appended CSV fields

The first 31 fields retain their prior meanings. Two optional fields are
appended, producing 33 columns:

| Field | Meaning |
| --- | --- |
| `cumulative_moved_survivor_events` | Sum of the per-cell-action counts of surviving descriptor identities whose slot changed |
| `cumulative_pair_swaps` | Number of certificate pair swaps performed by the cell controller |

The first field is not a globally deduplicated set of identities. The same
identity moved by two different actions contributes twice. A pair swap moves
two surviving identities and contributes one pair swap. The inherited
`cumulative_survivor_transfers` field charges three conceptual descriptor
transfers for that swap, including its temporary. These quantities are
intentionally distinct and none is a retired CPU instruction count.

`cumulative_modeled_descriptor_store_bytes` totals the declared field-width
stores in the cell's insertion, removal and certificate-flip primitives. For a
vacancy transfer it includes the destination word/owner and clearing the source
owner; for a pair swap it includes the two word/owner destinations. It does not
measure memory-controller traffic or dirty-line writebacks. It also does not
count every ABI temporary, staged rehash-vector write, new-directory zeroing,
allocator metadata write, native value replacement or owner extraction during
rehash. Overflow-counter updates remain separately counted. Wall-clock timing
includes executed work even where these partial source-level counters do not.

Counters are cumulative since the particular map was constructed. The first
lookup row already includes construction work. The growth phase constructs a
new map, and its cumulative counters include the initial eight witness inserts
even though `grow_after_8` times only subsequent inserts. Do not divide a raw
cumulative counter by timed operations and call it an exact per-operation
physical cost without adjusting for those boundaries. Non-certificate variants
leave the two added fields absent instead of inventing comparable measurements.

## Correctness gates and evidence boundaries

The map tests retain arbitrary routing-hash collisions, full-width extreme
keys, random replacement/delete/reinsert histories, growth and shrink, native
address stability, exact destructor counts and partial-hash panic recovery.
They also construct a valid state with every continuation counter positive and
require negative queries to terminate after one complete region cycle. The
construction explicitly exercises an empty region with a positive certificate
through which a query must still reach a displaced record.

The release harness smoke checks exact checksums, 33-column output, stable
native addresses across growth and actual selected-order rotation. Its tiny
workload timings are **validation output only**, not performance evidence.

Formal measurements retain the general limitations in `METHOD.md`: virtualized
hardware labels, no available PMU events, whole-process RSS/PSS, batch rather
than individual-request percentiles, and separate dependent/independent/hot
access patterns. The regional representation is a new candidate under study;
its performance outcome must come from the source-bound formal rows.

## C8: isolate the continuation getter and target ISA

C8 adds `CertificateMap<V, S, EMBEDDED, TWO_FIELDS = false>` and the label
`word_certificate_two`. The default remains the C7 getter. When both constants
are true, only the query's continuation read uses
`CertificateCell::continuation_two_fields()`. Every membership mutation,
certificate flip, overflow update, allocation and rehash still uses the same
implementation. The side-counter variant continues to maintain the same
encoded layouts and reads the side counter.

The new getter examines owner presence and full words at the first two
descriptor positions. Writing those presence bits as `p0, p1` and words as
`w0, w1`, its expression is:

```
(p0 & p1 & (w0 < w1)) | (!p0 & (p1 | (w0 != 0)))
```

This uses the existing admitted occupancy masks: multi-member cells have both
first owners present; singleton position carries the bit; empty cells carry it
in `w0`. It avoids reconstructing the complete occupancy mask for this getter.
The two positions remain within the same cache line, so the change does not
claim to reduce the number of directory lines read. Compiler inlining, common
subexpression reuse after key matching and target ISA can change the net
instruction effect. Static wrapper code generation alone does not establish
the integrated lookup cost.

The five selected C8 controls are:

```
--filter word_certificate,word_certificate_two,word_certificate_side,word_explicit,hashbrown_boxed
--scenarios hit,miss,dependent
```

Five formal rounds balance ordinal execution position as above. The planned
sizes are 128, 16384, 262144 and 8388608 records. This is a focused read-path
experiment; it does not add new claims about update throughput or concurrency.
The run manifest and raw rows establish which planned runs actually completed.

The same frozen sources produce two retained binaries: the default release
target and a separate release build with `RUSTFLAGS='-C target-cpu=native'`
under `target/c8-native`. The latter is needed because generic target code can
lower occupancy extraction differently from instructions available on the
visible Xeon. Candidate comparisons must be made **within the same target
mode**. Different-time default/native runs also differ in host scheduling and
other time-dependent conditions; their absolute speeds are not a strict
measurement of the compiler flag alone. Neither build supplies PMU counts.

The C8 gate passed 31 library tests and all-target Clippy with warnings denied.
Its new map test covers uniform and fully colliding routing, delete/reinsert,
growth/shrink, native ownership and addresses, positive continuation cycles,
identical physical layouts and equal mutation-work counters between old/new
getters. The cell test also varies inactive words to check that the predicate
does not rely on an unstated dead-word ordering.

Each release binary's validation smoke uses 32 records, 128 requested
operations, three rounds and the five selected controls. Each yields 45 rows
with 33 columns, equal actual/expected checksums and the expected active-list
rotation. These read-only smoke rows are not growth tests or performance
evidence; growth and address guarantees are checked by the library tests.
Exact commands, source/binary hashes and smoke checks are recorded in
`verification/c8_harness_receipt.json`.
