# C5 native results: an arena locator helps prepared access, not the whole engine

## Decision

The C5 movable arena preserves the admitted guarded callback contract and
produces a focused prepared-access benefit over the matched boxed controls.
At 65,536 keys, arena-side prepared throughput costs 28.066 ns per read versus
43.696 ns for boxed-side, approximately 36% less. Baseline prepared access costs
28.966 ns and overlaps the arena's range. Ordinary arena read, churn and scalar
transaction medians do not establish a general advantage. Removing individual
record allocations was therefore insufficient to solve the ordinary path.

The exact-expiry advantage remains a property of the compact gate family.
At 65,536 keys, boxed-side and arena-side sparse expiry cycles cost 2,120.943
and 2,155.468 ns respectively, versus Baseline's 28,476.073 ns. Replacing Boxes
with arena ownership neither creates nor uniformly improves that benefit.
The arena-side sparse-cycle P99 also has one substantially worse run, retained
below. The result selects a useful locator relation, not a universally superior
state-storage implementation or an originality claim for ordinary arenas.

## Frozen evidence and independent derivation

- Source checkpoint: `a1d8df5bbb353763d6b5a298525d4c63bb06053f`.
- Actual shared native executable SHA-256:
  `ce093a8c3f83e980f49af271f032733d98e7d97bdc113c5b43a22887fb21a0aa`.
- Throughput: **240 rows**, raw SHA-256
  `46f0f7098f535e17ff68aadef5e8d6f81ba0c665bed10c56eb38f5c795df0d99`.
- Separate all-operation latency: **60 rows**, raw SHA-256
  `13632bb05775288678c0faf673ed30d4a94e76e1a23bb5d9dcddd598595248f5`.

The matrix manifests, all rows and unchanged-source/binary verification receipts
are under `results/c5-internal/` and `results/c5-internal-latency/`. Independent
validation checks the exact case Cartesian set and order, all successful exits,
actual kind/workload/size/shard fields, operation counts, units, affinity,
per-row executable hashes, elapsed-to-per-action arithmetic, and sample counts.
All 32 recorded source files match the frozen manifest. The two native passes
share identical source and executable bindings.

All **48 throughput and 12 latency checksum/count/unit groups contain all five
modes**, with matching results. Miss and stale-cycle checksums are zero; renewal
and sparse-cycle results match their complete action counts. Aggregate identity
remains weaker than complete semantic correctness. Separate core correctness,
panic, ownership, collision, slot-reuse and recovery tests carry that obligation.

The independent CSV/JSON summaries retain all 80 throughput and 20 latency
configurations, with three-run minima and maxima. Throughput contains 181,200,000
measured actions and latency 4,575,000, with another 3,000,000 warmup actions
across both passes. Their units differ by workload and must not be flattened
into a single API-operation rate. No timing outlier was discarded or replaced.

## What is actually matched

All modes use Rust 1.100.0 / Edition 2024, one worker on logical CPU 0, 16 shards,
the same deterministic standard hasher, native `u64` keys/values and the same
request trace. Each invocation performs 10,000 warmup actions. Throughput uses
1,000,000 ordinary actions or 20,000 complete expiry cycles at 4,096 and 65,536
keys. Latency uses 100,000 ordinary actions or 5,000 complete cycles at 65,536
keys, with every action timed. Cases are shuffled within three repetitions.

Both boxed and arena controls use the same 64-byte cell, 48-bit fingerprint,
overflow representation and lazy conservative expiry certificates. Inline modes
pack the gate into the cell; side modes store a contiguous `u64` gate array.
The arena replaces individual Box owners with general `usize` slot coordinates
and a vacant-slot chain. It does not narrow IDs to fit this benchmark's key count.

The common contract is a valid native borrow throughout its guarded callback,
owned values without a Clone requirement, exact logical keys/TTL, and the
specified atomic update/transaction effects. Permanent outer-V addresses across
separate operations are not part of the Baseline contract. The C1–C4 boxed
implementation's stronger address invariant remains unchanged in those frozen
controls. See `../audit/native-address-contract.md` for the reviewed boundary.
Moving an owned Vec/Box handle also does not copy its owned payload allocation.

Prepared access is its own workload. Baseline caches query/hash/shard; the boxed
candidate caches a directory coordinate that is revalidated; the arena candidate
caches an arena coordinate and validates occupancy, full hash and exact current
key under the current guard. A valid arena hint bypasses the directory. This is
current-key access, not an old-incarnation capability or an authoritative cached
absence. The performance phase is read-only; slot reuse and invalidation remain
correctness-test obligations, not a measured concurrent-churn advantage.

Strict renewal extension monotonically increases every selected key's deadline.
Baseline has no TTL-only API and performs a scalar-copy update; this is valid
for the chosen u64 state but says nothing about large or non-Clone payload cost.
`tx2` is one two-key atomic transaction. `churn` is a remove/insert cycle.
`sparse-expire` is expired renewal, full sweep and live reinsertion, while
`stale-expire` is expired Put, future Put and full sweep with zero removals.
Both expiry cases report the complete three-call cycle.

## Every throughput configuration

Median elapsed phase nanoseconds per named action. Exact ranges remain in the
independent CSV/JSON. These are amortized throughput values, not percentiles.

| Keys | Action | Baseline | Boxed inline | Boxed side | Arena inline | Arena side |
|---:|---|---:|---:|---:|---:|---:|
| 4096 | read | 23.766 | 39.604 | 39.745 | 45.118 | 43.684 |
| 4096 | miss | 24.799 | 25.735 | 23.969 | 27.662 | 25.801 |
| 4096 | prepared | 19.403 | 21.638 | 19.532 | 19.133 | 18.169 |
| 4096 | renew-extend | 65.022 | 84.695 | 78.731 | 84.459 | 81.665 |
| 4096 | tx2 | 108.677 | 172.792 | 133.165 | 145.035 | 138.697 |
| 4096 | churn | 46.962 | 95.065 | 88.784 | 90.189 | 91.175 |
| 4096 | sparse-expire | 1195.788 | 728.840 | 628.518 | 675.996 | 598.992 |
| 4096 | stale-expire | 1178.130 | 694.059 | 576.595 | 668.672 | 587.319 |
| 65536 | read | 34.956 | 62.929 | 61.949 | 65.499 | 61.395 |
| 65536 | miss | 26.119 | 30.430 | 28.262 | 28.411 | 34.817 |
| 65536 | prepared | 28.966 | 46.647 | 43.696 | 29.688 | 28.066 |
| 65536 | renew-extend | 96.071 | 142.014 | 140.258 | 139.594 | 136.766 |
| 65536 | tx2 | 150.200 | 240.030 | 199.110 | 205.863 | 212.857 |
| 65536 | churn | 76.501 | 138.927 | 136.875 | 144.455 | 141.584 |
| 65536 | sparse-expire | 28476.073 | 4136.464 | 2120.943 | 4068.014 | 2155.468 |
| 65536 | stale-expire | 28446.023 | 4293.204 | 2073.728 | 3831.959 | 2123.921 |

At 65,536 keys the arena-side prepared range is 25.821–29.025 ns, compared with
boxed-side's 43.501–85.013 ns. The difference survives the observed ranges;
Baseline's 28.454–29.177 ns overlaps the arena. The smaller 4,096-key prepared
ranges overlap more broadly. It would be inaccurate to turn either comparison
into a broad ordinary-lookup advantage.

Ordinary arena-side reads cost 61.395 ns at 65,536 keys, almost the same as
boxed-side's 61.949 ns; Baseline's median is 34.956 ns. Baseline's slow read run
at 73.300 ns is retained. Arena-side churn rises from the boxed-side median
136.875 to 141.584 ns, and transaction cost rises from 199.110 to 212.857 ns.
Inline results differ in places, but no single ownership representation wins
all operations. Removing one allocation path is not evidence that total work,
address dependencies or synchronization costs have decreased everywhere.

Dense side gates remain far cheaper than inline gates for the large expiry
scan, in both ownership models. Arena-side sparse and stale medians are slightly
higher than their boxed-side controls. The boxed-side sparse run at 4,091.803 ns
is retained along with its lower two runs. No cross-C4/C5 absolute time change
is credited to an algorithm; all causal controls here share the C5 executable.

## Prepared handles are warmed lazily

Every prepared handle starts with `hint=None`. Replaying the exact deterministic
source trace gives the following logical counts, recorded separately in
`results/c5-prepared-trace-counts.json`. They are derived request-state counts,
not hardware branch or cache-event measurements.

| Resident keys | Handles resolved by 10k warmup | First resolutions during 100k measured calls | First resolutions during 1M measured calls |
|---:|---:|---:|---:|
| 4,096 | 3,726 | 370 | 370 |
| 65,536 | 9,299 | 44,054 | 56,237 |

Consequently the 65,536-key prepared latency pass includes about 44% first
resolutions, while the longer throughput pass includes about 5.6%. Both are the
predeclared real paths, not an all-hints-hot lower bound. This difference prevents
using the throughput improvement to predict the shorter pass's tail percentiles.
The mixed warm/cold populations are explicit; no new warmup or selective rerun
was introduced after seeing the results.

## Separate closed-loop tails

Values are medians of the three individual runs' P99/P99.9 values, with each
run's range. No repetition samples are pooled, and timer overhead is included.

| Action | Mode | P99 ns, median [range] | P99.9 ns, median [range] |
|---|---|---:|---:|
| read | Baseline | 162 [144–162] | 292 [281–326] |
| read | Boxed inline | 274 [252–279] | 398 [370–401] |
| read | Boxed side | 297 [279–310] | 450 [427–456] |
| read | Arena inline | 248 [244–297] | 375 [363–453] |
| read | Arena side | 276 [276–289] | 403 [398–472] |
| prepared | Baseline | 303 [251–350] | 461 [385–517] |
| prepared | Boxed inline | 399 [393–452] | 621 [570–652] |
| prepared | Boxed side | 392 [367–394] | 552 [511–555] |
| prepared | Arena inline | 322 [309–427] | 462 [451–728] |
| prepared | Arena side | 370 [248–424] | 578 [376–585] |
| renew-extend | Baseline | 214 [171–233] | 342 [339–390] |
| renew-extend | Boxed inline | 287 [251–338] | 485 [382–521] |
| renew-extend | Boxed side | 311 [300–344] | 499 [487–524] |
| renew-extend | Arena inline | 323 [250–333] | 470 [381–473] |
| renew-extend | Arena side | 316 [293–322] | 493 [447–493] |
| sparse-expire | Baseline | 126285 [124198–129106] | withheld |
| sparse-expire | Boxed inline | 51033 [36243–63499] | withheld |
| sparse-expire | Boxed side | 2580 [2355–3001] | withheld |
| sparse-expire | Arena inline | 7135 [6403–30276] | withheld |
| sparse-expire | Arena side | 2226 [2100–47427] | withheld |

Prepared throughput gains do not imply uniform tail gains. Arena-side prepared
P99 spans 248–424 ns and its P99.9 median is 578 ns, compared with boxed-side's
552 ns. The cold-coordinate mix and short phase are relevant differences, but
this experiment does not isolate how much each contributes to the tail.

Arena-side sparse expiry has P99 values spanning **2,100–47,427 ns**, despite
a 2,226 ns median. Boxed-side's corresponding range is 2,355–3,001 ns. That slow
arena run is a material counterexample to a stable arena tail win. Inline arena
has lower sparse-cycle P99 values than boxed inline in these runs, but this
neither removes the side result nor establishes a general service guarantee.

All 45 ordinary latency rows have 100,000 samples and descriptive P99.9 values.
All **15 sparse-cycle rows have only 5,000 samples and retain P99.9=null**. No
withheld percentile is reconstructed outside the frozen driver. These are
closed-loop service observations without an independent arrival/queueing model.

## Actual optimized work and remaining costs

The actual native ELF was preserved before any external rebuild. Its inspected
nm/objdump evidence is condensed in `codegen-c5-internal.json`. Both H variants
call common emitted ordinary/prepared code where LTO folds identical bodies;
variant attribution follows actual call sites, not a symbol's H=2 label alone.

The no-timer prepared loop at `0x2b920` calls the real prepared worker at
`0x3bfc0` and accumulates its return. The worker retains read-lock RMWs, coordinate
bounds, occupied-state checking, full hash and key comparison, native payload
load and unlock. Valid coordinates jump around the directory lookup at
`0x3c07c`. Boxed prepared access still loads its 64-byte directory cell and then
its owner pointer. Actual emitted handle strides are 40 bytes for arena and
48 bytes for boxed. Thus the full representation/path comparison also changes
handle footprint; timing does not isolate directory bypass alone.

A stronger next control is **not implemented in C5**: encode each positive
coordinate in `Option<NonZeroUsize>`, using `cell * 4 + slot + 1` for the boxed
coordinate and `arena_id + 1` for the arena. With coordinate arithmetic proved
against the admitted Vec capacity bounds, this can target matching 32-byte
prepared handles. Only a future matched build can determine how much of the
current benefit survives equal handle-array footprint. The approximately 36%
result above is the complete current path/layout effect, not an isolated arena
algorithm effect.

For this u64/u64 monomorphization the emitted arena-slot stride is 40 bytes,
with vacancy represented through a deadline-field niche. That is observed
compiler output for this type, not a promised generic Slot layout. It prevents
inventing an extra tag cost from a source-level enum diagram.

Ordinary arena reads still call the out-of-line prepare builder at
`0x3be31` → `0x37350`. The builder writes a None hint, but the caller retains a
conditional hint-validation path before the exact locator. A future minimal
direct ordinary lookup control could isolate that construction/codegen cost.
This is a concrete hypothesis from emitted work, not a measured explanation
or a change to the frozen C5 run.
It is also an unresolved implementation cost, not a mathematical lower bound
showing that ordinary arena lookup must remain slower. The direct-read and
equal-handle controls should precede a broader new bucket-layout experiment.

The side sweep at `0x4c039` loads its contiguous u64 certificate and skips native
owners when it proves the cell irrelevant. A failed certificate reaches actual
native deadlines and removal; replacement's native payload/deadline stores at
`0x4fe24` onward also survive optimization. No static instruction presence is
converted into retired instructions, cache misses or traffic counts.

Arena growth, movement of large inline V, capacity high-water retention and
allocator savings for growing workloads remain unmeasured here. Setup happens
before the phase; steady churn reuses vacancies. The scalar and 64-byte Vec
screens do not establish that a large inline payload is cheap to relocate.
A sparse arena also does not prove compaction or automatic capacity return.
These costs remain explicit future discriminators rather than inferred wins.

Raw wrapper CPU includes setup/warmup/teardown. Many native phases have only
one sampled memory observation, potentially before exec; those fields do not
establish engine footprint or true peaks. The external byte screen supplies
its own explicit known client/server endpoints. Hardware PMU, physical
reservation and verified topology remain unavailable, so #35 stays open.
