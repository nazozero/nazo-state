# Next minimal capacity control: smaller replacement leaves

**Source analysis only. Not implemented or measured.** The current strong-control
package remains frozen. Reducing reservation is not evidence of a complete-path
performance win; extra growth, native movement, lookup occupancy and lifetime
cost must be paid and compared before adopting any change.

## Observed reason to examine this one expression

The independently checked C2 counted census reports these requested live bytes
after inserting the second batch, minus each process's no-store baseline:

| Shape and initial N | Baseline | Grouped Swiss target 64 |
| --- | ---: | ---: |
| scalar, 65,536; 131,072 final objects | 12,847,360 | 18,655,232 |
| inline4096, 4,096; 8,192 final objects | 67,782,912 | 97,448,448 |

These are **live requested allocations**, not peaks, usable bytes or RSS. In
these four processes the same backing bytes remain after all native values are
removed; dropping the Store returns requested and usable live bytes exactly to
the process baseline. All 25 counted configurations balance in that final check.
See `c2-census-independent-summary.json`, `c2-census-independent-checks.json` and
the source-bound raw census rows. The 75 plain rows retain their full three-run
ranges; their variability does not support treating a memory difference as a
stable speed ranking.

## Where the extra reservation occurs

`grouped-swiss/src/map.rs::reserve_hashes` chooses a power-of-two group count
from `ceil((len + additional) / TARGET)`. When a full group-count epoch ends in
the single-insert trace, the count normally doubles. The replacement currently
constructs **every** new leaf with `HashTable::with_capacity(TARGET)`, allocates
the new group/gate vectors, and then moves old Records into their new logical
groups. New average occupancy is approximately `TARGET / 2` under balanced
hashing, while the request is still TARGET in every leaf.

The pinned hashbrown 0.17.2 `src/raw.rs::capacity_to_buckets` and
`bucket_mask_to_capacity` use the following actual large-table capacities:

| Requested insertion capacity | Allocated buckets | Insertion capacity |
| ---: | ---: | ---: |
| 32 | 64 | 56 |
| 64 | 128 | 112 |

Thus changing only the **replacement-leaf** request from 64 to 32 would remove
one initial bucket-allocation tier. It leaves the logical group count, native
Record layout, guards, hashes, expiry evidence and public APIs unchanged.
The explicit-capacity constructor is a different expression and is not part of
this proposed one-expression control. The zero-capacity census is particularly
sensitive to repeated replacement epochs.

The reviewed engine map SHA-256 is
`bc5fcf24aed6810a36acb3bfd035bd62e8c4f85c3355527d36bdcf31783ca2e2`.
The local pinned hashbrown raw source SHA-256 is
`fc20094ab11331b6d53b1a077ffe86d2bc459d1f99f71364d4d0c0101228b424`;
the package/checksum is recorded in the measured Cargo.lock. These capacity
claims were checked in that dependency source, not guessed from insertion
capacity multiplied by Record size.

## The cost that must not disappear from accounting

A 32-request leaf can hold 56 residents before it needs its next allocation.
As a global epoch fills toward average occupancy 64, many leaves may cross that
threshold and grow to 128 buckets/112 insertion capacity before the next global
regroup. Some skewed leaves can cross it during the regroup itself. The number
cannot be inferred from the mean; the exact fixed-hash occupancy history decides
which leaves cross and when.

For the census's one-record-at-a-time, insertion-only trace, and the pinned
large-table doubling rule, this introduces at most one additional local table
growth per leaf per global epoch compared with starting at 128 buckets. The
extra threshold is 56 residents; subsequent 112/224/... thresholds are shared.
Crossing it moves the existing native records, so an extra growth can move
56 full Records. With a 4 KiB inline payload, that is substantial payload work,
in addition to allocation/control initialization and the global regroup moves
that both policies already pay. This bound is for that declared trace, not a
general bound for arbitrary delete/reinsert histories or batched declarations.

Charges occur in `place` while migrating old Records, or in the destination's
`reserve` before the new insert/transaction is published. They belong to the
actual insert/growth/transaction operation. No amortization may omit them.
The smaller initial tables also raise their occupancy at the same resident
count, which can change probe work and ordinary positive/negative read cost.
Reduced footprint may help locality; neither direction is established here.

At a global replacement boundary, all new leaves are allocated while old leaf
allocations still exist. Smaller new leaves can lower that observed peak. An
early local regrowth can consume part of the saving. Allocator-interface peak,
final retained bytes, allocation count, full native moves, total phase CPU and
tails remain separate observations. In particular, no proposed byte saving here
is a measurement of copied bytes or a PMU result.

## Correctness and reserve-before-WAL reasoning

The proposed smaller initial capacity does not change logical membership:

1. The entire regroup still runs under the same exclusive shard guard. Each old
   Record moves through `place`, which incorporates its actual deadline into
   its destination logical group's gate and the shard lower bound.
2. Internal Swiss bucket relocation stays inside that logical group. A smaller
   capacity can cause more such relocation; it does not move an entry outside
   the expiry domain that justifies the gate. Physical hints still require the
   existing hash/key/group revalidation before every use.
3. After regroup, `reserve_hashes` still counts all declared potentially absent
   inserts in each actual destination group and calls that group's `reserve`
   before the durability callback. A batch with a concentrated hash pattern
   therefore receives its actual additional capacity, independent of the
   initial replacement request.
4. Transaction callbacks have ended before these native moves. No value borrow
   survives into reserve. The publication path retains its existing spare-slot
   prerequisite; the WAL decision is not moved before a possible allocation.
   Regroup on a rejected WAL decision may change physical placement/capacity,
   but not the logical old key/value/deadline state.

This supports a future minimal control without a new data structure. It is not
a substitute for the existing collision, growth, transaction, non-Clone/!Unpin,
Drop and durability gates after any actual change.

## Decision boundary

Finish and preserve the current C2/C3 strong-control package first. If the
follow-up is undertaken, keep the current target-64 implementation as the fixed
control, change only replacement-leaf reservation, and compare the complete
zero-capacity lifecycle plus ordinary/negative reads and insert/transaction
paths. Preserve all allocations, intermediate growth and native movement costs.
Adopt the change only if the complete-path tradeoff warrants it; a smaller
reserved-byte endpoint alone is insufficient.
