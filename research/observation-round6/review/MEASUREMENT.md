# Round-six measurement review

This review follows the user's revised objective: choose the least necessary
computation for the required semantics. Novelty is optional. The ordinary-native
tier may move objects when no borrow exists; a permanently stable address is
an additional, explicitly priced contract.

The reviewer also authored the benchmark adapters and runner. The audit below
is a separately implemented numerical and artifact cross-check, not an external
authorship-independent review and not permission to merge production `main`.

## C1: accepted source and complete evidence

C1 `c1-minimum-cost` completed and was marked `accepted=true` before this review
accepted its results. The source is
`fb36243217146078742078e290151b63f491d231`; its R1a change adds host filtering
to offline Cargo metadata and updates recovery documentation. It changes no
Rust implementation. The actual measured executable SHA-256 is:

`fb03adf898ef150eb24eaf95da351d6ba9ce0728183f7f1e92e30d58aadbc879`.

`audit_measurement.py` does not import the campaign runner. It independently
checks the full 300-process order, every cyclic map position, all raw stdout
and stderr hashes, source bytes against both the exact Git commit and current
workspace, and the actual executable. It reconstructs the value trace from
the seed, mixing function, dependent cycle and churn generation rules instead
of trusting `row.expected`. It also independently recomputes every summary
cell's complete round array, median and range.

C1 has **5,580 timing rows and 558 summary cells**: at each of three sizes,
eight implementations have 21 phases and two Baseline implementations have
9 phases, repeated for ten complete position-balanced rounds. All operation
counts, units, final lengths, semantic tiers, independent checksums and
reported structural byte identities passed the initial audit. Twenty source
files were bound. `C1_MEASUREMENT_AUDIT.json` is the machine-readable receipt.
The compact raw archive preserves original stdout/stderr bytes and their
manifest hashes; the audit can read those exact members without extraction.
The final post-packing audit passed all 600 members in the 90,609-byte archive,
including the original per-stream hashes, archive descriptor, unchanged
manifest and all independently recomputed summary cells. Its archive SHA-256
is `6ef4459e3ae0618b3c4d0b8cb4a8f1fd838fd07c484fd0d34a4b61816cd35be7`.

## What the measured comparison supports

For u64 keys at n=262,144, these are medians of complete-run averages:

| Implementation | Reserved build ns/entry | Growth ns/entry | Hit ns | Miss ns | Dependent hit ns | Churn ns/pair |
|---|---:|---:|---:|---:|---:|---:|
| Swiss HashMap, inline/no cached hash | 67.614 | 96.075 | 21.154 | 10.139 | 128.084 | 47.198 |
| Swiss HashTable, inline/cached hash | 76.298 | 104.460 | 24.347 | 11.255 | 131.471 | 51.161 |
| Address-color candidate | 82.876 | 75.851 | 35.613 | 13.563 | 189.510 | 70.874 |
| Same-color explicit routes | 77.272 | 76.000 | 31.589 | 13.984 | 194.007 | 82.459 |
| Same-color eager hash routes | 72.904 | 70.126 | 33.075 | 14.426 | 191.679 | 70.106 |
| Lean stable-native Swiss | 79.743 | 59.871 | 29.790 | 15.366 | 189.726 | 93.028 |
| Baseline inline | 124.005 | 161.245 | 60.412 | 28.568 | 151.102 | 99.695 |

These results favor the simplest inline Swiss HashMap for ordinary u64 lookup
and sustained churn in this campaign. They do not establish that it wins every
operation. The native-pointer controls can grow/rehash with less record-byte
movement: the lean boxed Swiss growth result is materially lower than inline
Swiss, and its whole `reserve(2*n)` median is 4.579 ms versus 23.310 ms for
inline Swiss HashMap. The address-color candidate's corresponding reserve is
4.979 ms; its special encoding is not needed to obtain that pointer-table
advantage. Same-color explicit routing is 4.483 ms in this event.

The address candidate does improve one narrow comparison: its reserve median
is lower than same-color eager routing's 7.398 ms. This scoped reduction must
remain visible. It does not compensate for the additional representation and
allocation contract across ordinary queries/churn, and does not support more
colored-address development merely to preserve an originality objective.

At n=16,384, cached-hash inline Swiss has lower read medians than the no-cache
HashMap in several phases, while the latter has lower build/churn medians.
The 256-entry case also has local reversals. There is no measured universal
ranking over all sizes and operations; choosing the simpler general control
is an engineering decision under the stated objective, not a dominance proof.

## Memory interpretation

At the n=262,144 initial reserved state, one representative retained round
reports these requested-storage totals:

| Implementation | Directory bytes | Native allocation bytes | Interpretation |
|---|---:|---:|---|
| Inline Swiss HashMap | 21,495,824 | 0 | Vacant bucket storage includes full inline records |
| Inline cached-hash Swiss | 25,690,128 | 0 | Extra cached hash increases each bucket's payload |
| Colored candidate | 6,291,456 | 17,039,360 | 520 slabs at 64-byte stride, including vacancies |
| Uniform candidate | 6,291,456 | 16,777,216 | 512 retained slabs |
| Lean boxed Swiss | 4,718,608 | 12,582,912 | Box object sizes only, excluding allocator overhead |

After half deletion and shrink, the colored candidate still retains all
17,039,360 native slab bytes. Its directory drops to 3,145,728 bytes. Lean
boxed Swiss reports 6,291,456 live object bytes and 2,359,312 directory bytes.
These are requested-object/storage bytes, not RSS/PSS or allocator usable size;
Box allocator overhead is not inferred. The Baseline does not expose its
internal table allocation, so its complete storage footprint remains unknown.

## Follow-up scope and remaining uncertainty

The no-cache HashMap must hash resident keys during rehash. A 64-byte owned key
can therefore reverse part of the short-key result. The single C2 follow-up
below resolves that concrete question with three controls and three balanced
rounds. Repeating the colored candidates or seeking an unqualified universal
winner is not necessary for the revised decision.

C1's process/run ranges are wide. For example n=262,144 ordinary HashMap hit
averages span 19.644–43.474 ns, and churn averages span 40.846–404.082 ns per pair.
The archive preserves those rounds. They are complete-run averages affected
by the shared guest; they are not individual request tails, and no P95/P99
service statement follows. Logical affinity and balanced position do not
establish hardware exclusivity. No PMU or retired-instruction counts were
measured.

Baseline's locks, TTL semantics and broader engine API remain required costs
where those features are required. A faster bare sequential map does not prove
that removing them is a correct engine optimization. The concrete direction
is to keep the simplest map/record shape that satisfies the actual engine
contract, then measure that complete integration if it becomes the authorized
next task.


## Separate census: accepted mechanism evidence

`audit_census.py` independently checked all 32 accepted census rows, four Rust
source bindings and the actual census executable. It reconstructed hash-bucket
and native-color populations from `h = mix(0x9e3779b97f4a7c15 ^ mix(id))` and
matched 240 allocation/population snapshots against all ten timing rounds.
The equal-size `[u64;4]` census payload is not the timed value trace; its
32-byte, 8-aligned layout and payload-independent allocator paths are enough
for this structural comparison. `CENSUS_AUDIT.json` retains the checks.

For the n=262,144 preallocated table, both address projection and its explicit
route control route 261,903 main records without the native hash in the first
split and still read 241 spill nodes. The second split projects all 262,144
records. Both eager controls charge 262,144 native hash routes for each split.
The counter deltas are exact logical path counts, not measured physical loads.

The from-empty map tells a different story. It performs 393,204 total rebuild
routes, of which only 180 use the four-bit projected window. The rest use the
native cached hash. The window is spent during the first four small growth
steps. A preallocated large split advantage therefore cannot be substituted
for a from-empty end-to-end growth advantage.

The full-collision 512-key fixture needs 16 colored slabs (524,288 raw bytes)
versus one unconstrained slab (32,768 bytes). After retaining just one key and
shrinking the directory, those raw slab allocations remain unchanged. This is
a measured requested-storage consequence of the selected color allocator,
not a lower bound for every allocator or state representation. It provides a
concrete reason to avoid adopting this representation under the revised
minimum-cost objective.


## C2: long-key and complete-collision question resolved

C2 `c2-key-cost` completed with `accepted=true` at source
`2343feb8c162c3caa46c47810893d5f25686095a`. A direct Git diff confirms no change
anywhere in the prototype from C1; the actual benchmark executable SHA-256 is
also identical. The independent audit passed all 18 process records, 306 raw
rows, 102 summary cells, 20 source bindings, and 36 original streams retained
in the compact archive. `C2_MEASUREMENT_AUDIT.json` records this final packed
validation. Archive SHA-256:
`cb72858db3bc627e0f73b67c7ffa52fb7ac123d89b9f531d73413d0ef0e66817`.

At n=16,384 with 64-byte owned keys, complete-run median averages are:

| Phase | Inline HashMap, no cached hash | Inline HashTable, cached hash | Baseline inline |
|---|---:|---:|---:|
| Reserved build, ns/entry | 71.839 | 84.145 | 103.508 |
| Growth from empty, ns/entry | 193.255 | 133.816 | 155.677 |
| Independent hit, ns/lookup | 78.583 | 77.592 | 108.915 |
| Independent miss, ns/lookup | 44.620 | 44.577 | 55.739 |
| Dependent hit, ns/lookup | 150.814 | 144.465 | 169.141 |
| Churn, ns/delete-insert pair | 144.397 | 137.020 | 170.537 |
| Whole reserve2, ms/call | 1.696 | 1.215 | Not applicable |

The long-key result prevents a blanket recommendation to remove cached full
hashes. The cached-hash control has lower complete growth and first-reserve
medians, while initial reserved build is slower and ordinary hit/miss medians
are close. Source inspection establishes that cached hashes avoid re-hashing
resident long keys during these table rebuilds. The exact total time difference
also includes record layout and HashTable/HashMap implementation differences;
it is not an isolated measurement of the hash instructions alone. Three
shared-guest rounds do not justify overstating the roughly 1 ns hit difference.

The collision128 fixture remained exact through all operations. Its independent
hit medians are 80.459 ns for no-cache HashMap and 97.746 ns for cached HashTable,
whereas dependent medians reverse to 149.390 and 88.877 ns respectively. The
HashMap dependent run range is 89.264–217.833 ns, so this is especially unsuitable
for a universal ranking. All complete hashes in that fixture are equal:
cached hashes cannot exclude any candidate. Differences involve layout,
execution path, dependency scheduling and shared-guest variation; no collision
resistance improvement follows from the cached-hash result.

### Stop decision

The stated choice is now sufficiently resolved to stop optional measurements.
Ordinary native storage does not require a Box, slab, permanent address, or a
new representation. Short-key inline Swiss HashMap is the simplest leading
control in the tested primary query/churn paths. Cached full hashes remain a
justified cost when resident-key hashing during growth/rehash matters; the
existing generic baseline should not lose that field based only on u64 data.
There is no evidence-backed reason to resume colored-address development for
this goal. Retain the exact results and scoped mathematical observations,
then evaluate any future production change under its complete required
concurrency, TTL and transaction semantics. No additional optional test is
needed to establish this checkpoint's conclusion.
