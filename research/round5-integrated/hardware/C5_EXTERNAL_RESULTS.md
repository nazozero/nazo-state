# C5 external results: movable ownership does not win ordinary byte access

## Decision

The predeclared C5 external screen completed **120 retained rows** and
**621,000,000 measured operations**, with zero operation errors. Arena-side
ordinary read and mixed-throughput medians are slightly worse than its boxed
side-lazy control in all four worker/workload configurations. Baseline leads
mixed throughput and Kevy Embedded leads read throughput at both worker counts.
The arena's prepared-access result from the native discriminator therefore
does not establish a general external-engine advantage.

The byte screen keeps real ownership, payload access, locking and updates.
It overwrites existing immortal records, so it neither uses prepared locators
nor benefits from expiry-observation suppression. Existing-record replacement
already reuses the Box in the boxed control: this test does not measure removal
of a record allocation on every write. Larger growing states, inline payload
movement and retention remain unmeasured costs.

Valkey includes its real loopback TCP client/server path at depth one. Its larger
cost cannot be presented as an isolated storage-algorithm speedup. Physical
reservation, independently verified topology and usable hardware PMU remain
unavailable; #35 is still open and all results are exploratory.

## Exact frozen evidence and checks

- Source checkpoint: `a1d8df5bbb353763d6b5a298525d4c63bb06053f`.
- Actual optimized external executable SHA-256:
  `57d4f787ef22d554a586429cfc8a6241bfa13f5250bf9949abd1c9cfb6a36d1f`.
- Actual Valkey executable SHA-256:
  `8cc017f08079d4561883d5e6bf5302f85e22ec420c9456dd659776a881db4937`.
- Throughput raw rows SHA-256:
  `506c7354e7e9820de25b2df9fdf93355f2f9ca72878690fba1c82ef6bc44fbf3`.
- Latency raw rows SHA-256:
  `298f20366e2a0ef1aca19eabf9d0290ee07d1391e5bd6c0abc8f6109701b0a95`.
- Summary program SHA-256:
  `96451c943c589811bd350632704e0b745c25c278c7da27a5f61294392c2e2059`.

Both manifests contain the same **49 source-file bindings**, compiler output,
build arguments and actual executable hashes. Both completion receipts confirm
60 rows with unchanged bindings. Rust is exactly 1.100.0 / Edition 2024 and the
external release uses the recorded thin-LTO profile. Kevy Embedded is 7.0.0;
Valkey is 9.2.1, with reference provenance retained in `references.json`.

`summarize_external.py` verifies planned cases, actual variant/engine, worker
completion, declared operation counts, zero errors and per-operation sample
counts. The independent `results/c5-external-validation.json` additionally
checks actual key/payload/shard/memory/pipeline settings, observed CPU masks,
both complete source manifests and final sources against their recorded hashes.
The resulting JSON/CSV summary has all **40 configurations**, with every
three-run range; no sample was discarded and no favorable rerun was substituted.

There are **36 checksum accounting groups but 24 multi-engine comparisons**:
12 native-throughput groups of four engines and 12 latency groups of all five
engines. Their equal-prefix checksums agree. The other 12 are Valkey-only groups
with its shorter throughput prefix; they provide no cross-engine checksum
comparison. Checksums validate the consumed byte summary and successful paths,
not complete state semantics, collision handling or recovery correctness.

Throughput contains 606,000,000 measured operations and latency 15,000,000.
Each pass also performs 3,000,000 warmup operations, for **6,000,000 warmup
operations total**. The small pre-freeze debug smoke is separately retained in
`external-smoke-c5.json`; its 16 cases passed, with all timing discarded.

## Matched contract and measurement budget

The five engines are monomorphic Baseline, boxed side-lazy, arena side-lazy,
Kevy Embedded and Valkey. Each uses 4,096 exact 16-byte keys and 64-byte values.
Native engines request 16 shards; Valkey retains its server architecture and
one I/O thread. The seeded request prefix and byte payload match across engines.
Native hash secrets remain their construction choices, so exact directory
geometry is not controlled across external invocations.

The common operation is a borrowed-byte read consuming length and first/last
bytes, or replacement by an owned copy of the supplied payload. The comparison
uses the guarded callback contract; permanent outer-V addresses across calls
are not required. The arena may move owners between callbacks while preserving
the owned Vec buffer. This does not equate arbitrary native owned-return,
transaction closure, rollback or durable recovery APIs across engines.

Each pass is five engines × read/mixed50 × one/four workers × three repetitions.
Throughput uses 5,000,000 operations per worker for native engines, including
Kevy, and a declared 200,000-operation prefix for Valkey, with no per-operation
clocks. Latency separately uses 100,000 operations per worker for every engine,
timing every operation. Each case has 20,000 separate warmup operations per
worker. The full fixed commands are in `C5_EXTERNAL_PLAN.md`.

The one-worker logical mask is CPU 0 and the four-worker mask is CPUs 0–3.
The observed wrapper masks match every row. Valkey clients and server share
the same mask; workers can migrate within it. Cooperating benchmark/build work
was serialized, but no physical-core count or host exclusivity follows. Cases
remain shuffled within repetitions, and phase start/finish barriers remain in
elapsed throughput time.

C5 is a new executable with arena code added. All current boxed/reference
controls were measured again in that same executable. Absolute C4/C5 changes
may include guest variation and compiled layout effects and are not attributed
to the arena. C1's historical enum Baseline wrapper is also excluded from such
cross-checkpoint attribution; C5 uses the unchanged monomorphic adapter.

## Every throughput configuration

Median phase nanoseconds per successful operation across all workers, with
minimum/maximum over the three runs. Four-worker values measure aggregate
throughput cost; they are not single-request latency.

| Engine | Workers | Read phase ns/op, median [range] | Mixed phase ns/op, median [range] |
|---|---:|---:|---:|
| Baseline | 1 | 39.249 [38.917–41.126] | 51.686 [50.435–52.373] |
| Baseline | 4 | 30.009 [29.218–30.846] | 62.389 [61.280–64.495] |
| Boxed side | 1 | 54.974 [53.344–56.788] | 69.608 [69.072–72.601] |
| Boxed side | 4 | 31.496 [30.839–54.229] | 68.913 [68.125–73.026] |
| Arena side | 1 | 55.779 [54.950–60.094] | 70.833 [69.789–73.788] |
| Arena side | 4 | 33.711 [33.306–33.853] | 70.382 [69.399–75.266] |
| Kevy Embedded | 1 | 32.111 [30.968–32.340] | 61.214 [60.830–61.582] |
| Kevy Embedded | 4 | 23.777 [23.593–25.074] | 86.914 [86.162–91.496] |
| Valkey TCP | 1 | 7961.690 [7598.355–8352.248] | 7866.996 [7833.429–8842.894] |
| Valkey TCP | 4 | 12089.406 [11865.154–12658.054] | 12750.345 [11981.088–13450.002] |

Arena-side's 55.779/33.711 ns one/four-worker read medians are not better than
the boxed control's 54.974/31.496 ns. Its 70.833/70.382 ns mixed medians likewise
exceed the boxed control's 69.608/68.913 ns. The matched ranges often overlap;
these data do not isolate a precise small regression, but they provide no
ordinary-path win. Boxed-side's slow four-worker read run at 54.229 ns remains
in its range and is not removed to improve that conclusion.

Baseline leads the two mixed medians, at 51.686 and 62.389 ns. Kevy leads reads,
at 32.111 and 23.777 ns. The arena is faster than Kevy on the four-worker mixed
median but slower on the one-worker mixed median, with different CPU usage.
That conditional ranking does not meet the requested broad performance goal.

The boxed and arena mixed medians remain nearly flat from one to four workers,
while Baseline and Kevy mixed throughput worsens. Valkey's four-worker aggregate
throughput is also worse than its one-worker throughput. These outcomes are retained, including the
actual shared server/client CPU budget. They describe this finite depth-one
workload on this guest, not a universal scaling law for any contender.

## Separate all-operation tails

Every latency worker contributes 100,000 samples. A run's aggregate contains
100,000 samples for one worker or 400,000 for four workers. Values below are
medians of three **within-run quantiles**, followed by their ranges. Runs are
never pooled and timer overhead is not subtracted. P99.9 remains descriptive:
there are only 100 observations beyond that rank per worker. P50/P95 and
per-worker/run maxima are retained in the raw rows and full summaries.

| Engine | Workers | Workload | P99 ns, median [range] | P99.9 ns, median [range] |
|---|---:|---|---:|---:|
| Baseline | 1 | read | 154 [139–163] | 285 [265–326] |
| Baseline | 1 | mixed50 | 147 [139–149] | 295 [275–302] |
| Baseline | 4 | read | 251 [246–252] | 335 [317–349] |
| Baseline | 4 | mixed50 | 444 [375–465] | 32622 [2080–37764] |
| Boxed side | 1 | read | 197 [176–224] | 368 [303–1677] |
| Boxed side | 1 | mixed50 | 170 [168–200] | 340 [311–414] |
| Boxed side | 4 | read | 273 [270–302] | 382 [371–430] |
| Boxed side | 4 | mixed50 | 501 [450–506] | 35626 [26489–94237] |
| Arena side | 1 | read | 159 [148–209] | 332 [282–14089] |
| Arena side | 1 | mixed50 | 170 [164–174] | 322 [315–330] |
| Arena side | 4 | read | 272 [176–281] | 389 [349–441] |
| Arena side | 4 | mixed50 | 568 [519–594] | 32886 [24337–46134] |
| Kevy Embedded | 1 | read | 129 [128–142] | 266 [245–275] |
| Kevy Embedded | 1 | mixed50 | 175 [173–178] | 353 [311–362] |
| Kevy Embedded | 4 | read | 207 [190–228] | 283 [275–338] |
| Kevy Embedded | 4 | mixed50 | 628 [610–745] | 15798 [12259–16305] |
| Valkey TCP | 1 | read | 23562 [23561–24994] | 93932 [89079–96282] |
| Valkey TCP | 1 | mixed50 | 26115 [23066–31383] | 101449 [90168–119776] |
| Valkey TCP | 4 | read | 162919 [140421–235336] | 1457949 [399273–2155926] |
| Valkey TCP | 4 | mixed50 | 141673 [140948–150260] | 456565 [398969–502793] |

Arena-side's single-worker mixed P99 equals the boxed median at 170 ns, while
Baseline is lower at 147 ns. The arena's lower single-worker read P99 median
does not yield a stable P99.9 advantage: one arena read run reaches 14,089 ns
at P99.9, despite a 332 ns median. That reversal is part of the evidence.

At four-worker mixed access, arena-side P99 is 568 ns versus boxed-side's
501 ns and Baseline's 444 ns. Arena and Baseline P99.9 medians are close at
32,886 and 32,622 ns; boxed-side is 35,626 ns with a 94,237 ns slow run. Kevy
has a lower mixed P99.9 median, 15,798 ns, despite its worse throughput and P99.
There is no single tail/throughput ordering to advertise.

All three arena four-worker read runs contain maxima of approximately
4.04–8.06 ms. Other native engines also have multi-millisecond maxima. Closed-loop
sampling, scheduler placement, lock contention and the finite request window
remain relevant; the present evidence does not assign their causal shares.
These observations are not response times under an independent offered-load
process or a sustained latency guarantee. Valkey's four-worker tails remain
much larger, and its retained maximum also varies substantially.

## CPU, RSS and PSS

This table uses the **throughput pass only**. Mean CPU is explicit client-plus-
server process CPU seconds divided by phase elapsed seconds. The counters have
10 ms resolution. Native throughput phases last about 0.155–1.830 seconds;
small accounting differences, including ratios slightly above one for some
one-worker runs, do not prove physical-core occupancy or better efficiency.
The much shorter latency phases are excluded from fine CPU-efficiency ranking.

RSS/PSS is the larger of two simultaneous client-plus-server endpoint totals
for each run, followed by the median across three runs. All endpoint ranges are
in the summary. These are not continuous peaks or an allocation census. RSS
counts shared pages in each process; PSS apportions them. Code, allocator and
worker memory are included. The latency pass additionally holds sample vectors
and must not be used as a state-storage footprint comparison.

| Engine | Workers | Workload | Mean CPU ratio, median [range] | RSS endpoint KiB | PSS endpoint KiB |
|---|---:|---|---:|---:|---:|
| Baseline | 1 | read | 0.973 [0.968–0.976] | 2916 | 2219 |
| Baseline | 1 | mixed50 | 0.991 [0.955–1.006] | 2888 | 2186 |
| Baseline | 4 | read | 3.699 [3.679–3.728] | 2960 | 2259 |
| Baseline | 4 | mixed50 | 3.442 [3.422–3.549] | 3012 | 2315 |
| Boxed side | 1 | read | 0.982 [0.975–0.986] | 2940 | 2239 |
| Boxed side | 1 | mixed50 | 0.992 [0.984–1.006] | 2920 | 2219 |
| Boxed side | 4 | read | 3.794 [2.821–3.842] | 2968 | 2267 |
| Boxed side | 4 | mixed50 | 3.461 [2.951–3.472] | 3036 | 2335 |
| Arena side | 1 | read | 0.998 [0.983–1.004] | 2924 | 2223 |
| Arena side | 1 | mixed50 | 0.988 [0.976–1.003] | 2924 | 2223 |
| Arena side | 4 | read | 3.783 [3.678–3.812] | 2936 | 2234 |
| Arena side | 4 | mixed50 | 3.509 [3.395–3.588] | 3024 | 2323 |
| Kevy Embedded | 1 | read | 0.989 [0.969–0.997] | 3568 | 2871 |
| Kevy Embedded | 1 | mixed50 | 1.007 [0.986–1.013] | 3612 | 2915 |
| Kevy Embedded | 4 | read | 3.743 [3.390–3.815] | 3640 | 2943 |
| Kevy Embedded | 4 | mixed50 | 2.997 [2.672–3.151] | 3692 | 2995 |
| Valkey TCP | 1 | read | 0.992 [0.982–0.994] | 9684 | 8036 |
| Valkey TCP | 1 | mixed50 | 1.002 [0.984–1.004] | 9784 | 8136 |
| Valkey TCP | 4 | read | 1.441 [1.395–1.444] | 9900 | 8252 |
| Valkey TCP | 4 | mixed50 | 1.394 [1.364–1.470] | 9908 | 8260 |

The native Baseline/boxed/arena endpoint PSS medians are close, approximately
2.1–2.3 MiB, with no demonstrated arena footprint advantage. Kevy's are about
2.8–2.9 MiB and Valkey's explicit client/server totals about 7.8–8.1 MiB.
Those full-process observations do not establish bytes per record or the cost
of future arena growth and capacity retention.

The generic wrapper's descendant discovery can omit the known Valkey child,
and short invocations can have only a pre-exec memory sample. Its retained
`process_tree_*` memory fields are explicitly excluded from totals here. The
driver knows the actual server PID and observes it directly. Whole-process
wait4 CPU includes setup/warmup/teardown and is not substituted for phase CPU.

## Actual optimized path and next discrimination

The exact release ELF and complete nm/objdump output were preserved between
throughput and latency. `codegen-c5-external.json` records actual worker ranges:
arena-side at `0xa7830`, boxed-side at `0xaab40`, and monomorphic Baseline at
`0xb35b0`. They retain key hashing, exact lookup, shared-lock operations,
borrowed payload byte loads, owned payload copy, native mutation and checksum
contribution. This is actual emitted measured-path evidence, not a stand-alone
helper compiled with different settings.

The arena worker calls its Store mutation at `0xa7f39`; mutation reaches
`RegionMap::replace` at `0xa167f`. The Vec descriptor and native deadline stores
at `0xd5996` onward survive LTO, and the side-lazy gate write is present at
`0xd5a1f`. Exact arena lookup is folded under the H=2 symbol at `0xa27f0`, which
the real H=4 worker calls. Baseline directly invokes its volatile native
mutation at `0xb3d64`, without the old enum wrapper. Static presence of allocation
or lock branches is not converted into per-operation event counts.

C5 therefore retains a useful prepared coordinate path with explicit proof
boundaries, while ordinary byte operations still favor the existing references.
The next controls remain unimplemented here: equal-size packed positive handles
to separate coordinate bypass from handle-array footprint, and a direct ordinary
read path to remove the native benchmark's observed prepare-wrapper overhead.
`C5_RESULTS.md` records those controls and the remaining large-payload/growth
questions. No extra cases or source changes were introduced into these 120 rows.

No hardware cycles, retired instructions, cache/TLB misses, coherence events,
physical reservation or independent topology measurements are supplied.
Software CPU time and source-derived counts do not fill those unavailable fields.
No durable, arbitrary transaction, expiry or owned-return superiority over Kevy
or Valkey follows from this external byte screen.
