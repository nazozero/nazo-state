# Independent prior-evidence and cost audit

Reviewer: the separate `audit_round6` agent. This reviewer did not author the
round-six implementation or the round-seven controls. This is an internal
independent source review, not external peer review or a performance campaign.
No compilation or CPU timing was run for this audit.

## Objective and fixed evidence

The controlling objective is the least necessary work under equivalent
correctness, native ownership, lifecycle, concurrency, TTL, transaction and
durability requirements. The eventual engine must be compared with Kevy,
Redis/Valkey on complete-path throughput, CPU, memory and P95/P99/P99.9. A
sequential dictionary result can select a storage component; it cannot by
itself justify an engine change or waive those requirements. Prefer removing
work and representation before adding machinery. Novelty is not a goal.

The restored Q6 R3 is
`dcd79a70eea2dbd3939fddb242e87d7d79342efc`, branch
`research/34-observation-round6`, PR #44. Its C1/C2 campaigns are complete.
The measured Rust implementation is unchanged between C1 source
`fb36243217146078742078e290151b63f491d231` and C2 source
`2343feb8c162c3caa46c47810893d5f25686095a`. Read the inherited
`research/observation-round6/RESUME.md`, `REPORT.zh_CN.md` and
`BASELINE_AUDIT.md`; do not repeat the colored-route experiments as unfinished
work.

Existing evidence supports direct inline storage for ordinary native values,
ending colored-address/permutation development, and retaining the possibility
of cached resident hashes. It does not prove SwissTable hardware-optimal, nor
does it isolate the net effect of the hash field in every workload.

## Source references and reproducibility

Repository-relative references below are to Q6 R3:

| Source | Relevant locations | SHA-256 of inspected bytes |
|---|---|---|
| `research/observation-round6/prototype/src/bin/bench.rs` | Value 12; Bytes64 66; cached record/control 313-380; direct HashMap 382-421; Baseline adapter 423-461; reads 613; churn 696 | `aead8db249f02e7568f014fb03444a18fc0273fdf32993909abfdbb0b221931d` |
| `research/observation-round6/prototype/src/lib.rs` | synthetic FastBuild/FastHasher 20-53 | `51ccd35b8fd377709d71d493585ae91c03d197ba62bf3b7ee48aa2ac4aba4ec2` |
| `src/store.rs` | Record 69; PreparedRead 106-138; prepare_read 222-233; mutate 305-360; transact 383-463 | `802e96bfd78dec73ecac30f5ab4984721fe6d3fad225a05a4766ab3f65a3dfd4` |

The upstream dependency inspected is exactly **hashbrown 0.17.2**, from the
cached registry package. Its source can also be located through
[docs.rs source](https://docs.rs/crate/hashbrown/0.17.2/source/src/).
Line locations refer to the cached source bytes, not the HTML wrapper:

| hashbrown source | Relevant locations | SHA-256 |
|---|---|---|
| `src/raw.rs` | capacity conversion 104-165; effective capacity 182-196; insert/tombstone check 1027-1045; entry search 1123-1129; rehash/grow decision 2746-2797 | `fc20094ab11331b6d53b1a077ffe86d2bc459d1f99f71364d4d0c0101228b424` |
| `src/table.rs` | public entry 412-430 | `b26ec8acb9c14d01167b114db25e1457e3f0a7f223d773108cf1a0f2ae1eb2c1` |
| `src/control/tag.rs` | fingerprint representation | `497ba44e1b8097f3807bfcf2d03af4a027c055e9b6131bc28c9bca7519c81684` |
| `src/control/group/sse2.rs` | 16-byte Group, load, match_tag 72 | `48d6a32bd33cab31ad02da118d7193c960c096f5619814613b927a5292cc0226` |

The cache root used during review was
`/workspace/scratch/f24e11454917/toolchain/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/hashbrown-0.17.2/`.
That local path is a provenance aid, not a reproduction dependency.

## What C2 did and did not isolate

The long-key comparison simultaneously changed several things:

| Property | Direct HashMap | Cached inline control |
|---|---|---|
| API | `HashMap<K, Value>` | `HashTable<InlineNode<K>>` |
| Element layout | `(K, Value)`, Rust layout | `#[repr(C)] { hash, key, value }` |
| Candidate validation | complete Key Eq | complete hash comparison, then Key Eq |
| Rehash callback | hash resident Key again | load resident cached hash |

The larger hash field, field positions, API/code generation and extra
candidate filter can all affect results. C2 supports its reported whole-path
tradeoff; it is not an isolated measurement of hash recomputation. The
inherited report already states this limit correctly.

An economical new control set holds HashTable API and record layout constant
while separately changing (a) recompute/load in the resident rehash callback
and (b) full-hash prefilter/direct Key Eq. A truly lean record without the
field remains necessary to price layout, rather than pretending unused
padding is free in every instantiation. These are ablations of existing work,
not new data structures.

The production Baseline already caches each resident hash, but its inherited
lookup predicates do not compare that field before Key Eq. For example,
PreparedRead at `src/store.rs:133-138` finds by hash then compares the borrowed
key; mutate at line 313 likewise compares Key directly. The round-six cached
control uses the additional comparison at bench lines 329/343/357. Adding a
prefilter to an existing field is therefore a concrete zero-new-metadata
candidate, not an already demonstrated production improvement.

## Occupancy, key distribution and lifecycle scope

The main Q6 live populations 256, 16,384 and 262,144 are powers of two.
For these ordinary table sizes, hashbrown computes the bucket count by
rounding `capacity * 8 / 7` up to a power of two (`raw.rs:156`). A table
reserved for n such entries has 2n buckets: about **50% live occupancy**.
The 2n and 4n reservation phases reduce it to about 25% and 12.5%.
These are fair matched conditions, but not evidence about near-maximum
occupancy. A matched 50% versus approximately 85% experiment is a new question,
particularly for misses, full-hash filtering and sustained delete/new-key
churn. Record actual buckets or allocation geometry, not just live length.

Fixed live population also does not imply fixed physical capacity. Tombstones
can consume the growth budget. `raw.rs:2763` chooses in-place rehash only when
the prospective live population is at most half the table's full capacity;
otherwise it conservatively grows. Capture the observed capacity evolution
instead of labeling all churn-induced resident hashing as the same kind of
rebuild.

The C2 Bytes64 key is an owned Vec with a 56-byte common prefix and a differing
8-byte suffix. It is a useful expensive-equality case, not all long keys.
Length-mismatching keys, early mismatches and random contents have different
Eq costs. The shared FastHasher is a sequential synthetic mixer, not a
recommendation for production hashing. A mature fast hasher and the Baseline's
actual keyed default answer different practical questions; controls within
each comparison must use the same builder/seed and input trace.

Q6's timed Value is a 32-byte non-Clone scalar record. Other native ownership,
Drop and alignment cases were correctness-tested, not timed as that Value.
An owned Vec/String payload and a larger inline value can expose the remaining
allocation/lifecycle and movement boundaries without imposing an arena.
Input key buffers were prepared outside the prior timing intervals, while
container allocation and removed-key destruction occurred inside the relevant
operations. Preserve that disclosed boundary. Do not turn a table-only build
measurement into a claim about complete caller allocation and destruction.

## Correctness of full-hash filtering

For a matching resident/query pair, the required invariant is

`resident.borrow() == query => H_store(resident) == H_store(query)`.

This requires the usual compatible Hash/Eq and borrowed-identity contract,
stable resident Hash/Eq identity while resident, and the same stable hash
builder state/seed for insertion, lookup and rehash. In particular:

- Hash and Eq may not silently disagree between owned and borrowed forms.
- Interior mutation that changes a resident key's identity invalidates the
  collection contract; a cached hash cannot repair it.
- Reusing a hash from a different store/seed is not valid merely because its
  Key is equal. A mutable or nondeterministic custom builder must not change
  the mapping during the table's lifetime.
- Full-hash equality remains only a filter. Distinct keys with identical full
  hashes must still execute exact Eq. No collision can become a false hit.

Under these invariants, rejecting a different cached hash is exact. It may
avoid Key buffer access for tag matches that are false candidates. It does
not eliminate Eq for actual hits or full-hash collisions. The extra scalar
load/compare is paid for every fingerprint candidate examined, including the
true hit; layout and cache residency determine whether it is profitable.

## Resident cache versus PreparedRead

A resident hash is reached only after table routing and fingerprint scanning.
It cannot provide the hash needed to route a fresh arbitrary query before
that lookup. Both cached and uncached tables still compute a new query hash
unless the caller supplies a correctly bound prehashed query. A hit also still
needs complete identity verification. Resident caching mainly avoids hashing
stored Key bytes during rebuilds; its optional prefilter can avoid false
candidate comparisons.

The inherited `PreparedRead` caches the query hash and shard reference. It
borrows both the store and query, so its supported API is bound to that store
and query lifetime. It caches no bucket pointer or value, and performs current
lookup and deadline validation under the shard read lock on every read.
Consequently table capacity changes do not stale a cached bucket address.
The query's Hash/Eq identity must remain stable, including through interior
mutability, as already documented at `src/store.rs:106-113`. Store binding also
preserves the hash seed used when preparing it; exporting an unbound raw u64
hash would require a different contract. Any measured saving must include
preparation when it is not amortized by reuse and must not be relabeled an
ordinary arbitrary-query result.

## Entry pre-reservation is a real boundary

In hashbrown 0.17.2, `HashTable::entry` (`table.rs:412-430`) calls
`RawTable::find_or_find_insert_index` (`raw.rs:1123`), whose line 1129 executes
`self.reserve(1, hasher)` **before searching for the key**.

Blindly replacing Baseline mutate's find-then-insert path with entry can thus
rehash or grow at zero remaining growth budget even for a hit replacement,
Keep, Delete, a later callback panic or a failed before_publish. The inherited
Baseline first searches (`store.rs:313`) and reaches `insert_unique` only for
an absent Put (line 334). The raw insertion path first finds a reusable slot;
it grows only if the budget is zero and that slot is EMPTY, not DELETED
(`raw.rs:1027-1045`). This is useful lazy work avoidance.

An Entry-based candidate therefore needs a full-capacity hit/Keep/Delete and
failed-publication check before claiming fewer necessary probes. A guard such
as checking available capacity may preserve the boundary, but adds its own
branch/code cost and needs measurement. The existence of two calls is not a
proof of removable cost. No production Entry rewrite is recommended here.

## Net-cost model and what to measure

Use a fixed operation trace and semantics. Let R be the multiset of resident
hash requests actually caused by growth, shrink and tombstone rebuilding.
Let H(k) be the cost of recomputing a resident key's hash in its actual cache
state, and L(k) the cost of reading its cached field. With equal record layout,
hash function and API, the work directly avoided by cached rehash is

`sum_{k in R} (H(k) - L(k))`.

This is a bookkeeping model, not a universal additive CPU latency theorem:
overlap, dependency scheduling and cache state can change elapsed time. Count
R separately from timing; do not infer it from the speed ratio. Fresh query
and incoming-key hashes occur in both paths and are not savings in this sum.

For a lean-record comparison, charge the cache for additional stores and
record geometry. A u64 field is eight bytes, but the **stride delta** is
`size_of::<CachedRecord>() - size_of::<LeanRecord>()`; existing padding or
alignment can change that delta. Allocated bucket payload cost is approximately
bucket_count times that delta, not live_count times eight. Verify the actual
allocation size, including control/alignment effects. Larger records can add
Cache Line/TLB traffic and movement on every rebuild, even when hash work is
reduced. The relevant threshold is the measured rebuild/equality savings
exceeding these complete-trace costs, not a universal key-length cutoff.

For the full-hash prefilter with a field already present, let A be fingerprint
candidate visits and F the subset rejected by a different full hash. The
logical exchange is: add A cached-hash loads/comparisons, avoid F Key Eq calls
and their dependent content accesses. True hits remain in A and still execute
Eq; complete-hash collisions do not enter F. Separate census can establish
these counts. It cannot establish physical cache misses without hardware
counters, nor may its instrumentation contaminate the timed binary.

A large inline Value changes another term: rebuilds move its actual bytes.
Caching Key hashes does not remove those bytes. Moving a String/Vec handle
does not clone its heap buffer, whereas a large inline array is part of the
record being moved. A Box reduces record movement but introduces a pointer
dependency and allocation/lifecycle cost; no generic native-value requirement
forces it. Keep these contracts and operation mix explicit when deciding.

## Acceptance and remaining work

The smallest useful next experiment isolates resident rehash, existing-field
prefilter and real stride effects at matched occupancy, with short and long
keys and native ownership. A surviving candidate must then show benefit in
the unchanged Baseline execution path. Equivalent complete engine and
durability comparisons remain the final adoption gate, not a burden that can
be subtracted from the Baseline because an unlocked map is faster.

Preserve all balanced rounds and source/binary bindings. A shared virtual
guest, logical affinity and source/assembly inspection do not establish
exclusive physical hardware or PMU events. Batch averages are not individual
operation P95/P99/P99.9; label each measurement by its real sampling unit.
No universal cache threshold or engine speedup is established by this audit.
