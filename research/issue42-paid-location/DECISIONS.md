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
