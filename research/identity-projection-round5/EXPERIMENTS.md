# Physical experiment contract and causal boundaries

All Rust uses 1.100.0 / Edition 2024. Every accepted campaign has an exact
commit, per-file SHA-256, compiler, binary hash, invocation, complete row
coverage, round rotation, checksum checks and a separately instrumented census.
The runner refuses to overwrite a named result. Frozen binaries run in separate
detached checkouts; later source edits cannot replace earlier measurements.

## Semantics

The complete sequential dictionaries own arbitrary `Hash + Eq` keys and native
non-Clone values, return borrowed values, compare the complete key after hash
selection, replace values in place and return the exact removed/replaced value.
Surviving native allocations retain their addresses across owner movement and
capacity changes. An unbounded exact collision list is a charged fallback;
neither tags nor hashes replace equality. Hash/Eq panic tests precede mutation.
No TTL, native concurrent publication, transactions or durable commit is claimed.

All map controls use the same reproducible hasher and operation trace. Its
noncryptographic mixer is an experimental input, not a denial-of-service claim.
The same-node Swiss control uses hashbrown 0.17.2 `HashTable<Box<Node>>`, cached
full hashes, in-place replacement, and the same native layout. The second
campaign also uses an optimized Swiss node without the candidate's unused
overflow link. Both preserve the same user-visible native-address semantics.

## First campaign, source R1

Source `1f792de485078c8c6d20e5fbab398bb5e1830ddf` implements:

| Name | Physical information and finder |
|---|---|
| joint | One header, 24 occupied/eligibility/filter lanes, three owner lines; relocation discovered entirely from projected roles |
| node_role | Identical admissibility, tag lanes and successor policy, but relocation eligibility is read from cached hashes in native nodes |
| free_eager | All owner slots eligible; 15 filter bits; native cached hashes rebuild the projection on growth |
| free_window | Same free family; retains a 15-bit future-route window, consuming filtering discrimination as the directory grows |
| swiss_node | Mature hashbrown table with the same boxed native node |

For modes joint/node_role, the archived `tag_bits_remaining=12` field reports
dedicated fingerprint bits. Exact tag comparison also includes one of four
equally likely role classes under the uniform-hash model, supplying two more
conditional discrimination bits. Thus their total idealized projection
discrimination is fourteen bits, versus free_eager's fifteen; it is not a
three-bit filter handicap. Role eligibility remains a separate placement
constraint. No entropy claim is made for adversarial or correlated hashes.

Five rounds rotate all five controls through every order position. Initial
reserved maps and maps grown from empty are distinct conditions. Sizes are
256, 16,384, 262,144 and 2,097,152 u64 keys; separate 64/256-byte-key runs use
16,384 keys. Each read trace visits the whole set, and the dependent trace is
one full cycle whose next key comes from the returned native value. Sustained
churn removes existing keys and inserts new keys, rather than repeatedly
replacing a tiny fixed set. Incoming key allocations are prepared outside the
churn timer equally; native node allocation/free remains inside it.

The census is a later process with instrumentation enabled, not the timed
kernel. Modeled native-hash reads, owner transfers and tag widths are logical
program events. They are not retired loads, cache misses or coherence traffic.

### First hardware reversal

At n=262,144, the completed small campaign reports the retained-window growth
path with 2,987 native hash reads versus 294,894 for eager projection, eliminating
291,907 such logical reads. Nevertheless, full grow medians are 107.442 ns/insert
versus 61.492 ns/insert, and post-growth miss medians are 175.889 versus 20.362
ns/lookup. The retained window has only one remaining discriminating bit;
eager projection has fifteen. These are the same-source exploratory medians,
not a prediction from bit counts. The complete raw rounds and ranges are kept.

This rejects the inference that reducing migration native reads automatically
reduces complete dictionary work. Inserts also perform duplicate detection;
filter degeneration can make every later insertion and lookup inspect more
native candidates. The next campaign includes direct candidate census rather
than inferring that work from elapsed time alone.

The restricted-role family also has an essential free-placement control:
if the query already reads all header lanes, a role restriction may create
relocation without providing a necessary routing benefit. Equal successor
counts or fewer finder reads are not evidence that the restriction is useful.

## Second campaign: a future bit carried by physical owner order

The new candidate uses the fixed #26 quartet family on **unique native Box
addresses**, with tags traveling as opaque payloads. It encodes the immediate
next split bit while preserving a separate fifteen-bit explicit filter window.
The query does not decode pointer order. First split decodes that bit and
then deliberately switches to free placement until the next paid refinement.
An explicit 24-bit field in the same 256-byte tile is a mandatory control;
this one-bit candidate has no directory-line-size advantage over that control.

Six-control order-balanced runs include free_eager, free_window, pointer_window,
explicit_window, swiss_node and swiss_lean. The important new operation first
builds n records at reserved capacity and then calls `reserve(n)` once. It
checks increased capacity, exact values and sampled stable native addresses.
The reported unit is a **single reserve call**; a derived nanoseconds-per-
resident figure must be labeled as amortized migration work, not point latency.
Read phases after that same split are recorded separately.

Growing from empty alone is insufficient for attribution: the first hidden
bit is consumed when the first tiny tile grows, and reading those few native
hashes once can implement the same later window schedule. A late miss advantage
over the original window cannot therefore be credited to pointer encoding
without the preallocated split and same-schedule explicit control. Complete
build/churn costs must also be retained; expensive insertion encoding cannot
be hidden by a favorable standalone split.

## Hardware and statistical scope

The guest reports a Xeon Platinum 8573C label and 64-byte cache lines; CPU0
affinity succeeds. Physical resource exclusivity/topology is not established.
Cycles, instructions, cache-miss and branch-miss PMU probes return ENOENT.
`environment.json` preserves the actual probe. Issue #35 remains the formal
hardware admission gate; no local runner bypasses it.

All timing is exploratory shared-guest wall time. Aggregated request batches
reduce timer overhead; their P95/P99/P99.9 values describe **batch averages**,
not per-request service tail latency. Raw per-operation traces are intentionally
not retained. Report whole-round medians and ranges, maintain reversals, and do
not infer bus/coherence counts, physical cache isolation, or a general engine
victory from these data.

Requested node/directory/key bytes exclude allocator metadata and retained
RSS/PSS. Process memory and allocator retention require a separately declared
lifecycle measurement; the footprint census is not a physical-memory census.


## Third campaign: exact compiled controller and complete initialization

Source `e3044069ffa13af9d0ee42740cb25db460f3d146` keeps the naive pointer
controller and adds a 2,538-byte immutable exact-policy compiled table.
All map modes receive the same by-reference old-tile drain correction.
This source produced 450 timing and 90 independent census/query-census rows
in `results/c3-native-compiled`, five balanced rounds of five controls at
16,384 and 262,144 records. Initial reservation plus every native insertion
is now inside the `reserved_build` timer; owned incoming inputs are staged
outside equally. The raw unit is insert_including_reservation.

At n=262,144, compiled versus naive pointer medians are 94.183 versus
311.896 ns/build insertion and 278.932 versus 868.955 ns/delete-insert pair.
The explicit-bit control is 46.124 and 92.650 respectively; lean Swiss is
40.354 and 83.410. The compiled controller fixes a large prototype search
cost but has no established complete-path advantage. Its single-split median
is 17.997 ns/resident (derived from the whole reserve call), versus explicit
15.459, eager 25.068 and lean Swiss 13.043. All ranges and whole-call units
are preserved in the Chinese report and the raw summaries.

Exact compiled-plan equivalence is conditional on the same concrete address
state/request. Separate controls receive different actual allocator addresses;
their observed survivor-move counts need not match. After the C3 split, all
four tile controls have exactly 68 main false candidates over 262,144 negative
queries and no spill candidates. Query time differences cannot be assigned
to fewer such candidates. C3 binary inspection and independent numerical
review are recorded in review/C3_MEASUREMENT_REVIEW.md and related receipts.

The same R3 source separately supplies the local three-bit experiment in
results/c3-local-three-bit: 72 balanced CSV rows, six rounds, 128/4096 tiles.
This compares 24-slot mixed-radix pointer encoding and grouped40 with real
64-byte native Boxes, including allocation and churn destruction. Classes are
independent insertion attributes and change for the same serial key during
churn; this is local retagging, not deterministic-hash dictionary churn.
Decode is a batch routing pass, not a resize. Scalar local tag lookup is used;
the independently verified class-mask helper is not in that timed query path.
No global-directory, overflow, SIMD-query or concurrency claim follows.
The source-bound runner refuses to overwrite its fixed result directory.
