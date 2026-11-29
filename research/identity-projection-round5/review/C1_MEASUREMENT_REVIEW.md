# Independent review of the complete first campaign

Reviewed 2026-11-29. These are exploratory shared-guest measurements, not
physical-host admission or external peer review. Source:
`1f792de485078c8c6d20e5fbab398bb5e1830ddf`. Recorded binary SHA-256:
`5cb72ac670e698c3d5b7898950e91770a1b55780fef118a84ef4af91fc22e060`.

## Evidence integrity

A separate read-only Python audit read all three `c1-native-*` campaigns,
recomputed every retained stdout/stderr SHA-256 and each summary-file hash,
and recalculated every summary cell from raw rounds. It accepted:

| Item | Audited count |
| --- | ---: |
| Raw timing rows | 1,200 |
| Structural census rows | 150 |
| Median/minimum/maximum summary cells | 240 |
| Bound source files checked directly against `git show R1:path` | 8 |
| Matched joint/node_role structural snapshot pairs | 30 |

All campaign manifests report the same source-file hashes and binary hash.
The audit verifies that their recorded binary identity agrees; it does not
prove exclusive use of a physical core or infer PMU events. The frozen
runner's own receipts additionally cover complete row products, checksums,
balanced order and operation units.

Every paired restricted-family census agrees in capacity, node and directory
bytes, endpoint occupancy, descriptor widths and all counters except the
intended `finder_native_hash_reads`. That is useful causal evidence that the
header projection changes the source of move-eligibility information while
preserving the declared successor policy.

## The strongest falsification is complete-path window consumption

At 262,144 u64 entries, all five retained window grow-round averages exceed
all five eager grow-round averages. The same ordering holds for post-growth
misses, by a much larger margin:

| Complete operation | Eager median [min,max], ns | Retained window median [min,max], ns |
| --- | ---: | ---: |
| Growth insert, including all expansions | 61.492 [56.689,66.973] | 107.442 [104.736,138.319] |
| Miss after that growth | 20.362 [18.298,26.288] | 175.889 [151.825,1119.063] |

The corresponding census reports 294,894 eager migration native-hash reads
and 2,987 retained-window reads; 291,907 routes use the retained projection.
Both end with 946 spill records and identical requested node/directory bytes.
The retained tag has one remaining discriminating bit, while eager retains
fifteen. These observations reject the inference that removing the named
migration native reads is sufficient to make the complete insertion or
lookup path faster.

They do not alone identify a processor event as the cause. The mechanism
predicted by the representation is that weaker tags admit more exact native
candidates during duplicate detection and later queries. The second source's
separate candidate census tests that prediction without adding counters to
production `get`. Candidate-object work still must not be called measured
cache misses.

The 16,384-entry retained window has five remaining filter bits; post-growth
miss medians are 18.584 versus eager 6.672 ns. At 2,097,152 entries it has
already crossed a paid refresh and ends with fourteen bits. Comparing those
sizes as a monotone cache-capacity curve would confuse a representation epoch
with hardware effects. The large run pays 608,132 native migration hash reads
and records 1,751,146 projected routes; this refresh debt is present in its
complete grow path.

## The restricted-family benefit remains local

The joint header removes the node-derived finder's logical cached-hash reads.
At 262,144 entries, the post-churn census changes that counter from 289,517
to zero while retaining 14,638 counted local survivor moves. These are
cumulative counters including the initial construction; they must not be
attributed entirely to the timed churn without subtracting `after_reads`.

The corresponding median churn times are 126.453 ns for joint, 134.430 ns
for node-derived roles, 102.725 ns for unrestricted eager placement and
85.087 ns for the same-node Swiss control. This source-bound observation
does not establish confidence intervals, but it makes the causal boundary
clear: reducing the cost of repairing a restriction is a weaker claim than
showing that the restriction benefits the complete map. The unrestricted
control has no local repair moves to discover.

The archived restricted-mode `tag_bits_remaining=12` is the dedicated
fingerprint width. Exact tag comparison also includes four role classes
from two other hash bits. Under the uniform independent-bit model the full
descriptor therefore discriminates fourteen bits. The free fifteen-bit
descriptor has one additional effective bit; it is not a three-bit handicap
in this executable.

The counted local survivor moves also exclude moving an overflow owner into
a main vacancy. C1 retains `spill_promote_scans` but no dedicated promotion
count. A claim that zero `moved_owners` means zero owner movement is invalid.
R2 adds the promotion count; neither version's counters include every native
store or coherence transfer.

## Scope of the other outcomes

The small table has a useful favorable case for the unrestricted eager map:
at 16,384 entries, median churn is 33.113 ns per delete/insert pair versus
Swiss's 37.734 ns, with ranges [30.948,37.463] and [35.875,40.967]. Those
ranges overlap, and the ordering reverses at 262,144 entries. This is a
workload-specific result, not a general performance-boundary breakthrough.

The two-million-entry campaign is highly variable. Eager churn ranges from
166.657 to 1231.788 ns per pair, while Swiss ranges from 160.018 to 598.045.
Neither removing the slow rounds nor treating their medians as a stable
ranking is justified by this record. The raw outcomes remain useful for
identifying the hardware-admission uncertainty and avoiding false precision.

The 64- and 256-byte-key campaigns complete exact-key hashing/equality,
native ownership and the same operation contracts. They do not establish
universal long-key superiority. For 64-byte keys, eager growth median is
71.255 ns/insert versus Swiss 66.405; for 256-byte keys, retained-window
growth is 168.482 versus Swiss 162.778. Ranges overlap. These runs also do
not time deliberately equal full hashes or a serial all-miss dependency
chain; correctness coverage and independent misses have different scopes.

## What the next experiment must isolate

The native pointer family should be compared with both the fixed-window
scheme and an explicit next-bit field in the same header. A preallocated
whole-table reserve exposes a true whole-set routing decision. Growth from
zero alone spends the hidden bit on the first tiny expansion and can be
imitated by a cheap early epoch reset. The implicit candidate's complete
churn path must remain visible because every update maintains the family.

Use the lean Swiss native node as an additional strong semantic control.
Do not credit the candidate with defeating a mature map only after requiring
that map to carry an unused overflow pointer. The original same-node control
remains useful for isolating geometry; the two controls answer distinct
questions.
