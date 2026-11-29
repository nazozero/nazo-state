# Recovery checkpoint R2: pointer route family and first hardware reversal

Parent #34 is fixed at `1778a60935b851e463d02cc05b3a7b50d20b8fd3`.
Working branch: `research/34-identity-projection-round5`.

Completed: four complete sequential map modes, all using stable native nodes,
full key equality, arbitrary-hash overflow, cached-hash or projected growth,
shrink and explicit refinement. Eight semantic tests pass; strict all-target
Clippy passes. The independent local oracle checks 109,375 incoming requests,
12,870 Hall-deficiency cases and 19,260 future-route cases. P/Q publication
has a scoped adaptive-prefix proof and explicit false-miss/ABA/lifetime controls.
There is no native concurrent map or new accepted performance result at R1.

The complete R1 small/large/long campaign is now accepted: 1,200 timing rows
plus 150 separate structural-census rows, all source-bound to
`1f792de485078c8c6d20e5fbab398bb5e1830ddf`. Raw aggregate data, provenance and
all-round summaries are in `results/c1-native-{small,large,long}`.
The physical shortcut did not establish a general advantage: at n=262,144,
291,907 avoided migration-native-hash reads coexist with slower complete growth
and post-growth misses. `EXPERIMENTS.md` records the exact contract and limits.

R2 integrates unique native-address pointer quartets (MODE4) and a same-layout
explicit bitmap (MODE5). The extra bit is the immediate future route bit;
ordinary queries do not decode pointer order. Active/inactive representation
changes, exact collision fallback, shrink/refill and overflow promotion are
implemented. Fourteen tests pass, including 144,000 differential operations;
all-target Clippy and fmt check pass. An optimized lean Swiss control and
separate exact query-candidate census are added.

Next executable step: use a detached R2 checkout for
`measurement/runner.py --suite split --controls split`, six rounds with six
controls at 16,384 / 262,144 / 1,048,576 records. Include one large preallocated
`reserve(n)` and complete churn/reads. Do not credit late filter differences
from empty-map growth to pointer encoding; the first split is tiny and has a
cheap eager-refinement control. No benchmark is running when R2 is committed.

The separate 24-owner/three-bit permutation construction and grouped-count
countercontrol are still under independent development. Their future receipts
will be a later checkpoint, not retroactively part of the R1/R2 measurements.

Only published fixed checkpoints of other researchers may be imported.
Do not edit their branch or weaken the #35 formal-hardware gate.
