# C4 external results: the ordinary byte path still has no general win

## Decision

The fixed C4 external screen completed **144 retained rows** with zero operation
errors: 72 throughput runs and 72 separate all-operation latency runs. The
candidate gates retain the ordinary access cost seen in the native experiments.
Kevy Embedded has the best read-throughput medians at both worker counts;
Baseline has the best mixed-throughput medians. Some candidates have lower
four-worker read medians than Baseline, but the observed ranges overlap. This
does not establish the requested general advantage over Baseline and Kevy.

The compact gate's strongest C4 result remains the exact-expiry discriminator
in `C4_RESULTS.md`. This byte screen uses immortal records and provides no
expiry-observation savings to offset its representation cost. It tests real
ordinary reads and replacements, concurrency completion, tails and resources.
Valkey includes a real loopback TCP client and server; its much larger operation
cost is a deployment comparison, not a new table algorithm's isolated speedup.

All results remain exploratory. The guest does not satisfy the physical
reservation, topology or hardware-PMU admission conditions in #35.

## Exact retained evidence

- Source checkpoint: `095bd6835349a3b89d384cc74752695ceefed2ff`.
- Optimized external executable SHA-256:
  `964c27756a1c5340ad58087f9b94912f804afab9bb624bee4a1f5b7de7141ca9`.
- Actual Valkey executable SHA-256:
  `8cc017f08079d4561883d5e6bf5302f85e22ec420c9456dd659776a881db4937`.
- Throughput raw rows SHA-256:
  `611ac3838df07dc7ed7444286081cb22acefde5f57f90648ff3668d4bfd9f17d`.
- Latency raw rows SHA-256:
  `7a91f785c5395177a667bf85062f2fe14412d5e2ca7c40918f7931424f7adc4a`.
- Summary program SHA-256:
  `96451c943c589811bd350632704e0b745c25c278c7da27a5f61294392c2e2059`.

The full source lists, toolchain output, build arguments, actual operation
budgets, randomized execution order and before/after binding receipts are in
`results/c4-external-throughput/` and `results/c4-external-latency/`. Both
completion receipts report 72 completed rows and unchanged bindings. The two
source manifests and measured executable hashes are identical. Rust is exactly
1.100.0, Edition 2024, with the recorded thin-LTO release profile. The reference
versions and independently pinned source identities remain in `references.json`:
Kevy Embedded 7.0.0 and Valkey 9.2.1.

`summarize_external.py` independently checks every planned row, actual selected
engine/variant, worker completion, operation count, zero errors, and latency
sample counts, keeping phase modes separate. Key/payload/shard settings remain
recorded in each row. There are **36 checksum accounting groups**, of which
**24 compare multiple engines**: 12 native throughput groups and 12 all-engine
latency groups. Their equal-prefix checksums agree. The other 12 groups each
contain only the shorter Valkey throughput prefix; these singleton groups
provide no cross-engine checksum comparison.
The resulting `results/c4-external-summary.json` and `.csv` retain all 48
configurations and every three-run range; no slow run was removed.

This checksum-scope wording was clarified after evidence archive commit
`f2584d54191641e85e167a45b4dfaeb804cf7ccc`. It changes no raw row, measured
value or derived summary. The independent validation receipt now explicitly
distinguishes multi-engine checks from the Valkey-only accounting groups.

The throughput pass completed 756,000,000 measured operations and 3,600,000
warmup operations. The separate latency pass completed 18,000,000 measured
operations and another 3,600,000 warmup operations. Combined totals are
**774,000,000 measured and 7,200,000 warmup operations**. Matching checksums
validate successful operation paths and the consumed byte summary; they do not
replace full-state, collision, panic, exact-TTL or recovery correctness tests.

## Matched contract and deliberately separate tiers

Every case has 4,096 exact 16-byte keys and 64-byte values. The native engines
request 16 shards; Valkey retains its server architecture and one I/O thread.
Native reads borrow the payload and consume its length and first/last bytes;
replacement copies the provided bytes into owned state. The seeded request
prefix, payload and read/write choices match. Randomized hash secrets remain
engine construction choices; this screen does not control exact physical cell
geometry across engines. The native discriminator separately controls that.

Baseline uses the revised monomorphic volatile-byte adapter, with the same
wrapper shape as the candidate. C1 used a memory/durable enum wrapper. That
benchmark change, source evolution and guest timing variation rule out treating
absolute C1-to-C4 differences as candidate gains. C4 compares its contenders
within one frozen build.

Throughput uses 5,000,000 operations per worker for all native engines including
Kevy, and an explicit 200,000-operation prefix for Valkey. Latency uses 100,000
operations per worker for every engine. Each phase has a separate 20,000-op
warmup per worker. Three repetitions shuffle engine/workload/worker cases; the
complete predeclared commands are in `C4_EXTERNAL_PLAN.md`.

One worker is allowed on logical CPU 0; four workers use the mask 0–3. The
observed wrapper affinity matches each row. The Valkey server and clients share
that same total mask. Threads can migrate inside the mask; no physical-core
count, host exclusivity, frequency policy or IRQ isolation follows from it.
The cooperating timing lock and coordination exclude our own simultaneous
builds/benchmarks, not unknown host activity.

No persistence, arbitrary transaction closure, rollback, expiry or native owned
return is compared externally. Valkey has TCP depth one with real command and
reply processing, so its latency includes both transport and server work.
No network-free or pipelined comparison is inferred.

## Every throughput configuration

These values are elapsed phase nanoseconds divided by all workers' successful
operations, including phase start/finish barrier work. Lower is better. They
are **amortized throughput costs**, not request latency; four-worker values
must not be read as single-request service times. The separate latency pass
has timers and is not mixed into this table.

| Engine | Workers | Read phase ns/op, median [range] | Mixed phase ns/op, median [range] |
|---|---:|---:|---:|
| Baseline | 1 | 48.165 [39.647–63.983] | 68.516 [50.454–96.750] |
| Baseline | 4 | 40.431 [29.660–46.242] | 67.983 [66.125–80.113] |
| Packed | 1 | 66.390 [59.240–86.830] | 98.052 [74.093–101.333] |
| Packed | 4 | 32.759 [32.572–34.725] | 77.263 [72.842–81.120] |
| Inline lazy | 1 | 68.161 [54.856–69.430] | 87.564 [74.019–129.199] |
| Inline lazy | 4 | 35.693 [32.923–38.071] | 77.577 [70.993–113.119] |
| Side lazy | 1 | 57.036 [56.938–118.060] | 74.180 [73.643–83.971] |
| Side lazy | 4 | 35.599 [31.177–38.145] | 81.892 [72.333–82.632] |
| Kevy Embedded | 1 | 35.532 [34.010–36.482] | 95.758 [73.023–97.008] |
| Kevy Embedded | 4 | 24.083 [23.052–29.690] | 95.946 [95.021–101.447] |
| Valkey TCP | 1 | 8586.327 [8178.451–8954.797] | 9332.067 [7734.443–11876.566] |
| Valkey TCP | 4 | 13663.213 [12966.401–14744.948] | 13847.444 [13434.538–14444.196] |

At one worker all candidate read and mixed medians exceed Baseline's, and Kevy
has the fastest read median. At four workers Packed and the two lazy-gate
candidates have lower read medians than Baseline, but every candidate's observed
range overlaps Baseline's. Kevy still has the best read median. Baseline's mixed
median is lowest at both worker counts; the ranges leave no basis for a precise
small-effect significance claim.

No candidate clearly scales mixed throughput with four workers: the total
phase cost remains near or above the one-worker value while aggregate CPU
accounting increases. The shared-shard workload includes actual exclusive
updates. Lock contention and scheduling are plausible contributors, but the
current records do not isolate their physical costs.

Valkey's four-worker total throughput is worse than its one-worker total
throughput for both workloads. All runs and that reversal are retained. The
same CPU budget contains server and clients; this result is specific to the
chosen depth-one deployment and shared guest, not a universal Valkey scalability
claim. There is no post-hoc rerun to obtain a more attractive median.

## Separate closed-loop latency

Each worker retains 100,000 timed operations. Each run's aggregate has 100,000
samples at one worker and 400,000 at four workers. The following entries are the
**median of three runs' within-run quantiles**, followed by the smallest and
largest such quantile. Repetitions are never pooled. Every operation is sampled;
timer overhead is included and is not subtracted. P99.9 has only 100 observations
beyond that rank per worker and is descriptive. P50/P95 and each run's maximum
are also retained in the JSON/CSV and raw per-worker records.

| Engine | Workers | Workload | P99 ns, median [range] | P99.9 ns, median [range] |
|---|---:|---|---:|---:|
| Baseline | 1 | read | 207 [186–232] | 377 [375–406] |
| Baseline | 1 | mixed50 | 162 [155–205] | 323 [305–395] |
| Baseline | 4 | read | 268 [248–271] | 371 [354–377] |
| Baseline | 4 | mixed50 | 485 [447–569] | 42202 [18011–44054] |
| Packed | 1 | read | 213 [195–300] | 402 [346–499] |
| Packed | 1 | mixed50 | 189 [182–280] | 358 [349–490] |
| Packed | 4 | read | 279 [278–292] | 409 [391–418] |
| Packed | 4 | mixed50 | 356 [165–553] | 703 [261–1421] |
| Inline lazy | 1 | read | 173 [168–185] | 362 [319–418] |
| Inline lazy | 1 | mixed50 | 205 [172–233] | 428 [324–429] |
| Inline lazy | 4 | read | 278 [251–292] | 391 [376–420] |
| Inline lazy | 4 | mixed50 | 638 [486–640] | 17824 [1509–86673] |
| Side lazy | 1 | read | 172 [163–182] | 325 [323–347] |
| Side lazy | 1 | mixed50 | 186 [165–216] | 389 [311–423] |
| Side lazy | 4 | read | 271 [269–285] | 398 [366–422] |
| Side lazy | 4 | mixed50 | 486 [459–529] | 29198 [1404–55485] |
| Kevy Embedded | 1 | read | 144 [135–221] | 312 [243–426] |
| Kevy Embedded | 1 | mixed50 | 251 [198–253] | 572 [528–606] |
| Kevy Embedded | 4 | read | 203 [189–235] | 304 [296–397] |
| Kevy Embedded | 4 | mixed50 | 684 [631–773] | 21637 [19306–22769] |
| Valkey TCP | 1 | read | 57868 [51031–69707] | 218544 [197536–675542] |
| Valkey TCP | 1 | mixed50 | 57798 [56273–61714] | 223407 [211067–249675] |
| Valkey TCP | 4 | read | 180167 [176055–188786] | 509930 [477385–549596] |
| Valkey TCP | 4 | mixed50 | 213765 [206372–223854] | 856803 [791485–893349] |

The four-worker mixed tails change the ordering. Packed's median P99 is 356 ns
and its median P99.9 is 703 ns, compared with Baseline's 485 ns and 42,202 ns.
However, Packed's three runs still contain maxima of 6.20–6.65 ms. Its lower
quantiles do not establish absence of long stalls. Inline-lazy and side-lazy
mixed P99.9 ranges span 1,509–86,673 ns and 1,404–55,485 ns respectively, making
a stable tail advantage unsupported. Kevy's mixed P99.9 is also much higher
with four workers than one. Read-only quantiles generally remain smaller, but
multi-millisecond maxima occur there too.

These are closed-loop service observations, not response times under an
independent offered-load/arrival process. The short finite phases, scheduler
placement, queueing at locks and variable worker overlap may change the tails.
No PMU or scheduling trace isolates those causes. Lower service quantiles do
not imply better sustainable throughput or a latency service-level guarantee.
Valkey's command path is separately much longer and its four-worker tails are
worse than the one-worker tails in this screen.

## CPU and explicit endpoint memory

The table uses **only the no-per-operation-timer throughput pass**. CPU is the
sum of measured client and, where present, server process CPU time divided by
elapsed phase time. It is an accounting ratio, not a count of occupied physical
cores. The underlying counters have 10 ms resolution; some one-worker ratios
slightly exceed one because endpoint quantization/window uncertainty is material
at this precision. Those values are retained without clamping. Native phases
last about 0.17–2.26 seconds; the much shorter latency phases are unsuitable for
fine CPU-efficiency ranking and are not used here.

For each run, RSS/PSS is the larger of the two **simultaneous client-plus-server
endpoint totals**, before and after the phase. The table gives medians of those
per-run values; all three-run ranges are in the summary. It is not a continuous
peak, an allocation census or bytes per resident record. RSS double counts
shared pages; PSS apportions them. The benchmark executable, allocator and
worker state are included. Latency-pass memory additionally contains the sample
vectors and therefore must not be read as state-storage footprint.

| Engine | Workers | Workload | Mean CPU ratio, median [range] | RSS endpoint KiB | PSS endpoint KiB |
|---|---:|---|---:|---:|---:|
| Baseline | 1 | read | 0.997 [0.958–1.000] | 2872 | 2167 |
| Baseline | 1 | mixed50 | 0.991 [0.934–0.992] | 2864 | 2167 |
| Baseline | 4 | read | 3.611 [3.222–3.759] | 2944 | 2247 |
| Baseline | 4 | mixed50 | 3.280 [2.933–3.372] | 2940 | 2239 |
| Packed | 1 | read | 0.994 [0.990–1.013] | 2916 | 2215 |
| Packed | 1 | mixed50 | 0.999 [0.928–0.999] | 2892 | 2191 |
| Packed | 4 | read | 3.709 [3.629–3.807] | 2952 | 2251 |
| Packed | 4 | mixed50 | 3.106 [3.088–3.274] | 2964 | 2263 |
| Inline lazy | 1 | read | 0.984 [0.979–0.998] | 2844 | 2143 |
| Inline lazy | 1 | mixed50 | 0.960 [0.946–1.005] | 2808 | 2107 |
| Inline lazy | 4 | read | 3.730 [3.572–3.842] | 2844 | 2143 |
| Inline lazy | 4 | mixed50 | 3.119 [2.400–3.437] | 2888 | 2187 |
| Side lazy | 1 | read | 0.984 [0.966–1.017] | 2908 | 2207 |
| Side lazy | 1 | mixed50 | 1.000 [0.998–1.005] | 2828 | 2127 |
| Side lazy | 4 | read | 3.624 [3.251–3.817] | 2952 | 2251 |
| Side lazy | 4 | mixed50 | 3.041 [2.747–3.380] | 2940 | 2239 |
| Kevy Embedded | 1 | read | 1.000 [0.987–1.013] | 3484 | 2787 |
| Kevy Embedded | 1 | mixed50 | 0.986 [0.982–0.990] | 3640 | 2943 |
| Kevy Embedded | 4 | read | 3.675 [3.621–3.839] | 3620 | 2923 |
| Kevy Embedded | 4 | mixed50 | 2.934 [2.750–2.941] | 3508 | 2811 |
| Valkey TCP | 1 | read | 0.990 [0.988–0.990] | 9708 | 8058 |
| Valkey TCP | 1 | mixed50 | 0.991 [0.964–1.002] | 9724 | 8026 |
| Valkey TCP | 4 | read | 1.374 [1.317–1.428] | 9856 | 8166 |
| Valkey TCP | 4 | mixed50 | 1.392 [1.376–1.433] | 9840 | 8192 |

Native endpoint PSS medians are approximately 2.1–2.3 MiB for Baseline/candidates
and 2.7–2.9 MiB for Kevy; Valkey's combined client/server medians are approximately
7.8–8.0 MiB. These observed full-process endpoints do not isolate descriptor
layout savings, and small differences cannot justify a per-key memory claim.

The generic wrapper's task-children discovery omitted known Valkey children on
this guest, and short latency invocations can finish after only a pre-exec
sample. Its `process_tree_*` fields are retained for audit but explicitly
excluded from total-memory analysis. The driver knows the actual server PID,
so the endpoint totals above include it. Whole-process wait4 resources also
include construction, warmup and teardown and are not substituted for phase CPU.

## Actual optimized execution and research consequence

`codegen-c4-external.json` records the actual release ELF inspected after the
throughput pass and before latency. The exact executable and full nm/objdump
outputs were preserved. Inline-lazy's timed worker begins at `0x9e3e0`,
side-lazy's at `0x9fd60`, and monomorphic Baseline's at `0xa87d0`. They retain
key hashing, shared/exclusive lock RMWs, exact lookup, payload byte consumption,
checksum work and real replacement calls.

The candidate workers call their actual `Store::mutate`, which reaches
`RegionMap::replace` and writes the native payload descriptor and deadline.
Inline native stores at `0xb925a` onward and side native stores at `0xba008`
onward survive LTO. The Baseline timed worker calls its direct volatile
`Store::mutate` at `0xa8f84`, without the historical enum wrapper. LTO folds
identical gate-family lookup under an H=1 symbol; actual H=2 and H=4 workers
call that emitted locator. Allocation/copy branches exist, but their static
presence is not a count of allocations on every operation.

The accepted C4 mathematical direction is therefore narrow: compact,
conservative expiry certificates can suppress complete native observations,
and lazy repair can avoid specific upward maintenance. Dense side storage is
the strong expiry control. External ordinary-byte results require further
physical representation work before a general engine-performance claim can
be made. A subsequent arena experiment may examine that remaining cost, but
must preserve the exact requested API contract and compare a matched boxed
control. It cannot erase C4's negative results.

Hardware cycles, retired instructions, cache/TLB misses, coherence/RFO/HITM,
physical reservation and independently verified topology remain unavailable.
No modeled counter or extrapolated durability benefit is substituted. #35
remains open.
