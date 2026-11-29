# Mathematical / physical feedback ledger

## C1: complete path, first shared-pair construction

Measured engine source: `ab9e82515015ee72a8666e3de815ec739bd75397`.
Internal runner: `d386cc4e1c3e10f3c5dc1ff1e0e9d17c93b6021a` (engine unchanged).
45 external byte rows and 84 scalar/native/TTL rows are retained. All operations
succeeded; cross-variant internal checksums agree in all 21 workload/repetition
groups. Actual measured binaries retain the locks, key/payload loads, clock and
mutation work. Codegen existence is not hardware-retired event evidence.

At 4,096 scalar keys/16 regions, three-repeat medians (ns per named operation):

| Operation | Baseline | Joint pair | Route + cached minimum | Joint pair + cached minimum |
|---|---:|---:|---:|---:|
| Ordinary read | 74.618 | 103.057 | 126.515 | 123.075 |
| Prepared read | 56.851 | 59.315 | 74.374 | 55.250 |
| Later-deadline renewal | 179.084 | 243.915 | 226.262 | 314.443 |
| Two-key transaction | 368.176 | 447.210 | 440.150 | 706.436 |
| Expire one + sweep + reinsert | 3847.110 | 3942.982 | 2870.458 | 2588.773 |

Ranges and every observation are in `hardware/results/c1-internal/`; some ranges
are broad. Baseline renewal uses an equivalent scalar-copy update because its
public API has no TTL-only change. No payload-copy speedup is inferred from it.

**Decision:** the first shared pair is a correct closed representation, but its
metadata saving does not establish full-path superiority. In particular, the
same-layout cached minimum substantially improves the sparse-expiry cycle in
this screen. The two boxed deadline dependencies remain real work. Ordinary
byte-layer results versus Kevy/Valkey have different adapter/transport contracts
and do not reverse this conclusion. The original byte Baseline adapter also
dispatches a memory/durable enum; a direct monomorphic control is required next.

## C2: repair only invalidated evidence, strengthen both sides

The old pair is a sufficient witness after a renewal unless its strict minimum
is extended or a new earlier non-pair deadline appears. That gives a direct
update rule rather than unconditional repair: no-op/decrease keeps the witness;
non-pair change compares with the two old witnesses; strict witnessed-minimum
extension alone scans remaining owners. The previous minimum bounds unchanged
deadlines, so equality to that bound terminates the repair search.

The explicit cached-minimum control receives the corresponding exact
invalidation rule: insertions update the minimum directly, unchanged deadlines
do nothing, unrelated changes retain it, and removal/extension of a represented
minimum scans only when necessary. Both variants reuse a cell minimum in sweep
instead of reading it again for an unchanged cell. These are the changes being
tested; the construction's logical state and movement bounds stay fixed.

Next measurement targets early/late renewal, sparse expiration and transactions
at two sizes. It is not a rerun to select a prettier median. No C2 speed claim is
made before execution; all C1 failures remain.

## Next representation question

Can one dependent minimum load replace two without adding a side array? A
minimum-at-slot-zero family can, by moving the routing pair to slots 1/2. Its
unique-minimum representation fiber is halved and its worst move bounds change.
An established packed-selector control is also necessary: exact keys and full
hashes in native records permit a 61-bit inline fingerprint, leaving three inline
bits for a minimum index and continuation. This preserves exact logical keys,
but changes false-positive work. Neither bit packing nor map+priority indexing
is an originality claim. The comparison will test whether representation
freedom buys anything beyond a competent explicit physical encoding.

## Resource limits

All timings are exploratory in a shared guest. Hardware PMU events return
ENOENT; physical reservation is not established. The first 50 ms wrapper memory
sampling misses fast-process steady states, and guest child enumeration omitted
Valkey's child process. Use the explicit in-driver client/server RSS/PSS endpoint
observations for the C1 external resource comparison; they are not peaks.
CPU values have 10 ms tick quantization and do not support efficiency rankings for
short phases. Neither unavailable events nor missing peak data are imputed.


## C2 measured outcome and C3 response

C2 source is `1c6d5bbc66a0bb1482bedf519e1158a3abc4f5b5`; all 96 rows and
24 cross-mode checksum groups passed. At 65,536 keys, sparse-expiry medians
are Baseline27,594.691ns, joint30,434.238ns, route-cached10,918.956ns and
joint-cached10,924.029ns. The actual optimized loop retains two native
deadline dependency chains in the pair path and contiguous scalar metadata
in the cached path. This is code-existence evidence, not measured stalls.
C1/C2 Baseline times shifted greatly, so no absolute cross-round speedup is
attributed to the new repair rule. See `hardware/C2_RESULTS.md` for every row
summary, ranges, units and corrected interpretation of renewal-range names.

C3 implements the single-minimum family and the strong packed argmin control.
Both keep the 64-byte cell; SINGLE reads one boxed deadline but may move three
owners on renewal, while PACKED uses 61-bit fingerprints and explicit metadata
with zero renewal moves. Complete full hash and Eq key remain authoritative.
Q's latest published Box-address lift removes Key:Ord from all original and
new families without persisting addresses. Native point and transaction
semantics remain unchanged. Independent whole-store review includes Eq-only
non-Clone keys under total hash collision and exact lifetime tests.

The next C3 timing matrix compares baseline/joint/single/packed/route-cached
within one binary at 4,096 and 65,536 keys: reads, misses, renewal-range updates,
transactions, churn and sparse expiration, three repetitions. C3 has no
performance result at its source freeze. The C4 hypothesis in
`theory/OBSERVATION_GATES.md` is already written: enlarge the admissible family
from exact minima to sound lower bounds and measure eager/lazy same-layout
48-bit controls. It explicitly credits ordinary lazy caches and bit packing.


## C3 measured outcome and C4 response

All 180 C3 rows and 36 cross-mode result groups passed. At 65,536 keys,
Pair/Single/Packed/route-cached expiry cycles were 32.290/20.772/27.327/11.188 us.
One native deadline dependency helps in this workload, but is still inferior
to the dense cached stream. The actual ELF confirms fixed/indexed owner loads;
no PMU stall cause is asserted. Ordinary paths still lose to Baseline.

C4 changes the mathematical obligation from an exact minimum to a sound lower
bound retained beside the exact native state. Deletion/extension can preserve
that bound until an observation needs a scan. Four same-fingerprint modes cross
eager/lazy maintenance with inline/side-array placement. This can distinguish
maintenance scheduling from scan density. Both controls batch internal sweep
repair and reuse its final native minimum; no weak eager control is introduced.

The new monotone extension and deliberately stale-gate workloads expose both
saved updates and deferred debt. All seven modes, both sizes, all seven complete
paths and all repetitions are predeclared at C4 source freeze. No C4 speed result
is inferred from the proof or tests. The certificate intersection theorem is a
scoped integration criterion; a cheap finder and a physical win remain separate
obligations. Latest P's owned-return improvement is acknowledged while TTL
invalidates a tempting unrestricted FnOnce/root-CAS retry composition.


## C4 measured outcome and next owner question

C4 frozen source095bd683 completed all294 native throughput,84 native latency
and144 external byte runs, with source/binary gates unchanged. At65,536 keys
side eager/lazy sparse cycles cost1.976/2.080us; inline eager/lazy4.094/4.128us;
route-cached12.762us; Baseline27.913us. The same-layout lazy policy cuts the
strict-renewal medians about10–11%, but the side-eager sparse-cycle P99 is
1,998ns versus lazy2,422ns. Do not attribute all gate-family gains to laziness.
Ordinary scalar paths remain slower than Baseline, and the external byte screen
does not establish superiority over Kevy. Every broad range/reversal is retained.

Those ordinary-path losses reveal a stronger-than-required ownership choice.
The baseline protects borrowed V only within the callback, and its inline
HashTable can move Records on growth. C1–C4 stable Box addresses were necessary
for their address-rank family or an added implementation invariant, not the
general contract. Gate-only modes no longer require that rank. A sparse native
arena can remove per-owner allocations while validating reusable positive slot
coordinates under the current guard. Vacant slots can hold their own free-chain
link; stable generation-free coordinates are only current-key hints, never
borrow authority or durable incarnation. This motivates a minimal same-cell
C5 isolation rather than forcing P/Q/I algorithms into the guarded path.

The new construction must charge native Record movement during growth, vacant
slot footprint, enum representation and current-key revalidation. Read borrowing
remains zero-copy; a movable arena is not a zero-byte-growth or permanent-pinning
claim. The u32 full-hash cell, a grouped tile and a paged stable-address arena
remain unimplemented alternatives. No C5 performance result exists here.

## C5 measured outcome and the next falsifiable construction

The final C5 sourcea1d8df5 completed all420 retained aggregate rows:
240native throughput,60native tails and120external rows. No measured-source
edit or favorable replacement run followed the freeze. C1–C5 now retain1,347rows.

At65,536 keys, prepared side medians are boxed43.696ns / arena28.066ns, while
Baseline is28.966ns. Ordinary side reads are boxed61.949ns / arena61.395ns versus
Baseline34.956ns. Remove/insert arena141.584ns is not faster than boxed136.875ns;
the boxed sparse cycle2.121us and arena2.155us overlap. Removing per-owner
allocation does not by itself establish ordinary-path or churn superiority.

All four C5 external arena medians are worse than boxed-side, with overlapping
ranges retained: read1/4workers55.779/33.711ns versus54.974/31.496; mixed70.833/
70.382ns versus69.608/68.913. Baseline leads mixed and Kevy leads read. Existing
boxed overwrite already reuses its allocation, so that stream cannot identify
allocation-elimination benefit. All tails are retained, including arena native
sparse P99=47.427us and external single-worker read P99.9=14.089us slow runs.

Actual optimized code and handle census explain what still needs isolation.
Arena prepared lookup can bypass the directory, but its handle is40B versus
boxed48B. Warmup resolves9299/65536 handles, and the independently
counted100k measured prefix has exactly44054 first resolutions (full receipt
in hardware/results/c5-prepared-trace-counts.json). Ordinary arena read also
retains an out-of-line prepare-builder and hint-presence branch. Neither a
hardware-independent lower bound nor a pure pointer-removal speedup follows.

The next #42 source should first remove that ordinary-path wrapper symmetrically
and compare equally narrow positive coordinates. The subsequent structural
question is whether the locating table can itself own native records while
transporting conservative expiry evidence during already-paid placement.
For known incoming membership, min(old_bound,min incoming encoded deadlines)
is sound; departed members require no immediate upward repair. A target group's
fixed anchor must be used, and hidden relocation without incoming evidence is a
correctness counterexample. The direct-native table is unimplemented; the min
law is an elementary semilattice consequence, not a standalone novelty claim.

Latest P94f5288 adds an unimplemented descriptor interpretation/lifetime frontier
after its C4 OwnerMap elimination. Native deaths do not retire a shared descriptor
still reachable from another partition or a delayed installer. Whole expected-
View conflict semantics do not prove a global physicalCAS lower bound. These
results constrain future concurrency changes without adding a second collector
to the current guarded path. I/Q final checkpoints remainf069b7c3/b2d44bb.
