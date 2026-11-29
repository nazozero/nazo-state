# Research decisions and the user's objective correction

## 2026-11-29: minimum necessary cost takes precedence

The user explicitly corrected the objective during this continuation:
lowest necessary computation and best real performance are the highest goal.
Originality is optional, not an acceptance condition. Keep an existing algorithm
when it is already close to the best available direct implementation. Do not
add structure for theoretical unity, originality or continuity with prior work.
The shortest correct implementation takes precedence.

The inherited evidence remains useful, including negative results. No evidence
is erased or reclassified into a win by this objective change. The complete
285-observation C1 matrix remains fixed at source `4a1eaea9987341888b497be5aafbee671c5c1381`.

## C1 decision, before C2 measurements

At 65,536 native scalar keys, same-build ordinary read medians are Baseline
30.913 ns, boxed direct 55.737 ns, arena direct 57.262 ns. The direct arena
path does not beat its old 55.971 ns median. The builder-call deletion is real
in the linked ELF, but is not the main dictionary-path bottleneck.

Narrow fully resolved prepared reads preserve a local contrast: arena 24.485 ns,
Box 36.603 ns, Baseline 27.002 ns. This neither substitutes for fresh lookup nor
pays for preparation/growth/churn. Tail reversals remain in the records.

Therefore:

1. Keep symmetric direct reads and narrow hints as minimal controls. Do not
   infer an overall win, nor add more ownership components to rescue the arena.
2. Measure the already implemented direct-native physical group. If its wider
   native layout loses to Swiss, do not insist on keeping it.
3. Add a **conventional logical hash-grouped native Swiss table** as a stronger
   direct control. A group gate remains valid across Swiss's internal bucket
   movements because those movements do not change logical membership. Global
   regrouping is explicit and rebuilds exact incoming evidence. Keep native
   `Option<Instant>` gates; relative encoding is unnecessary for this control.
4. Use a single hash, preserve Swiss's high fingerprint bits while removing
   group-prefix bits from bucket routing, and prepare actual target leaves
   before durability. Ordinary reads return the direct found native record;
   coordinate construction is reserved for transactions/prepared reads.
5. Treat the previously derived general source-envelope scheme as optional.
   Its false-scan debt is an explicit reason not to add it without a net-cost
   advantage. A no-finite-TTL source certificate admits a simpler no-debt fast
   path, but even that waits for measurements identifying a useful bottleneck.

No C2 result was known when these choices were made. The grouped Swiss control
is established hashing plus a conservative local minimum, not an originality
claim. Target group size is a declared granularity, not a hard worst-case bound:
complete hash collisions can put all residents in one group.

## C2 native result, before C3 shard measurements

Source `a3afa0c9bb227fd829f8ea0b6c16d76f01847163` completed 294 throughput
and 147 separate tail observations. Independent replay checked every exact
trace checksum and expected final digest, every source/actual-ELF binding and
the aggregate arithmetic. The complete observations and all three-run ranges
are retained; the scope remains exploratory shared-guest measurements.

At 65,536 scalar keys, grouped-64 reduced ordinary-read median from Box-direct
57.833 ns to 42.405 ns, but Baseline remained 32.709 ns. Grouped-64 churn was
85.480 ns versus Baseline 64.210 ns, and tx2 159.842 ns versus 142.430 ns.
The full sparse-expire cycle was 1,076.983 ns versus Baseline 14,735.247 ns.
Read P99.9 was 414 ns versus 313 ns; sparse-cycle P99.9 was 41,172 ns versus
340,718 ns. These medians do not hide the reported adverse individual tails.

This is a tradeoff, not a replacement engine win. Do not promote direct-native,
Box/arena or grouped Swiss as the default on the strength of sparse expiry.
Keep Baseline as the ordinary-path reference and retain grouped Swiss only as
the simpler sparse-expiry candidate pending byte-path and lifetime evidence.

The next discriminator uses **unchanged Baseline code**: increase its existing
shard count to 64/256/1024 using the same already built native ELF. This moves
the existing per-shard expiry certificate to a finer granularity without a
second logical group layer. It also charges every additional guard in a complete
sweep and changes transaction shard occupancy. Those costs must be measured.
No prior 16-shard case is replayed; this is an explicitly later appended
configuration study, not a new contemporaneously randomized comparison to C2.

A coarse cost model is `T_sweep(S) = a*S + b*N/S + c` under uniform occupancy,
one due resident, and full S-position sweep. Its stationary point is
`S = sqrt(b*N/a)` when a,b are positive. This explains why increasing shards
indefinitely cannot be assumed free; the coefficients and actual optimum are
not inferred from instruction counts. For two independent uniform keys,
expected distinct shards are `2 - 1/S`; adversarial/hot keys require their
actual occupancy. No new indexing or concurrency algorithm is required to
test this alternative.

## Completed C2/C3 decision

All 12 declared matrices completed: 1,687 individual observations, with no
failed/slow observation replaced and no #37 campaign replayed. Independent
arithmetic/source/ELF/trace checks cover the complete package. External exact
state predictions use a separately authored Rust oracle, including every key's
expected final payload. Full ranges and adverse tails are preserved.

Unchanged Baseline 64/256/1024 controls confirm that full-sweep lock cost is
real: at 65,536 keys sparse-cycle medians are 4,538.988 / 6,014.976 /
17,588.348 ns. Default256 is also checked in the byte path. Those are appended
same-ELF configurations, not a contemporaneous C2 randomized comparison.

Grouped Swiss's sparse-expiry advantage does not extend to the complete byte
matrix. In its sixteen throughput conditions, its CPU-per-operation median
does not beat either Baseline16 or the later default256 control. Native lifetime
also exposes higher footprint and costly growth for large inline objects.
Keep Baseline's ordinary inline path as the starting implementation; retain
Box as a necessary large-inline control. No candidate becomes a general default
based on a favorable subset or a constructed aggregate score.

The lower regroup reservation discussed in `audit/NEXT_CAPACITY_NOTE.md` is a
specific unimplemented next hypothesis, not an accepted optimization. It may
trade less reservation for additional leaf growth/native movement. Do not add
adaptive routing, lifetime layers or source-envelope state to rescue a candidate.
P's new inline reader admission remains conditional on its participant/cost
model and its measured mixed-read regressions. Q's completed decision to stop
color-address expansion is inherited; I's dense/adverse cases remain binding.

All timing has ended. The post-measurement changes to the old crate reexport
lines are formatting only, solely to pass CI. The three workflows pass at
`578108ef5a2008dea6d6f98b6b4678d80290cb2b`; this is not relabeled as any old
measurement's source. Production main remains untouched, and draft #43 still
requires external independent review before a merge could be considered.
