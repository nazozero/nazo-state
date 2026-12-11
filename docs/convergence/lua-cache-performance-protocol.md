# Session D: script-cache end-to-end study protocol

This is a prospective study, not a performance result or adoption decision.
The common test tree is `4d6bb451020e2b528fca8f189ef9521b7769dbc0`
(`d8fa67b5f8f42cc9724851ee09dbcce9b0e649d9`); its direct candidate is
`8124bbfc6b86cfdf2805830d7426dea6e433e506`
(`8746b910ac032acfaf72ecd4b95f4317de016997`). Production identities remain
`c390072ffdecf14382b3b8bde7f8c5929cbe1e28` and
`f53b5e707364a9604fe66acdcb6dd2fc0e25a54f`. The seven shared public-oracle
sources are identical in both frozen test trees and their byte counts/SHA256
are pinned in `tools/redis_compat/cache_protocol.json`.

Both exact Embedded/TCP cache-contract tests must pass on each arm's actual
optimized runtime before observations begin. Actual features, codegen, runtime
rlibs, test execution and source identities are retained. The study keeps the
full fixed capability set, O3, LTO off, debug 0 and 128 codegen units. It does
not characterize default ThinLTO or an all-features build.

## Cases and prospective order

| Scope | Workloads |
| --- | --- |
| Memory × Embedded/TCP: 24 cases | GET without Lua; GET after public COMMAND initialization; pinned working sets 4, 3584, 3585; mixed 128 pinned/500 evictable; hot hit; 500-way round robin; seeded skew; mixed hit/miss/EXISTS/eviction probe; continuous unique EVAL; expansion/pin/eviction/flush/idle history. |
| Write/Sync × Embedded/TCP: 8 cases | Mixed pinned/evictable and continuous unique EVAL. |

Each window must satisfy **both at least five seconds and at least 10,000
acknowledged public commands**. It follows one cold command and 32 warmup
commands; ticks continue across these boundaries. Six paired blocks use seed
15806, shuffled case order, and three parent-first/three peer-first pairs for
each case. All 384 A/A observations and all 32 case gates precede any of the
384 A/B observations. A whole case has a 180-second deadline; workflow limit
is 240 minutes. Timeouts and regressions remain in raw evidence; no retry,
best-run selection, A/A subtraction or tail removal is permitted.

A/A gates use the median of all six within-block ratios: public throughput,
total unique-process CPU/public command and target CPU/public command must be
within 0.95–1.05; overall P99 within 0.85–1.15. Every individual adverse pair
remains visible even when the six-pair median passes. An incomplete case or
panel cannot authorize A/B.

3584/3585 are declared public working-set hypotheses. They do not reveal a
private map capacity. No benefit is extrapolated to 32-bit targets.

## Semantics and complete accounting

Every executed source performs a same-key native INCR and returns its source
ID, dynamic decimal nonce and counter. Every tuple is checked. All successful
Lua executions, including preparation and history, determine the terminal
counter and nonce. SCRIPT LOAD does not execute Lua. Plain GET verifies the
same 32-byte value every time. Public COMMAND initialization checks the full
461 top-level / 693 total row inventory.

The probe uses a six-command trace: newest hit; oldest EXISTS hit; unknown
SHA miss; new EVAL that overflows; old SHA EXISTS miss; old SHA EVALSHA miss.
The analyzer independently counts residue classes beginning at measured tick
33, so phase boundaries cannot erase inconvenient misses. History records
fill, pin, refill, eviction, FLUSH plus one multi-SHA EXISTS, a 500ms idle
observation, and reseed as separate phases.

Every phase retains raw CPU clocks, wall time, RSS/PSS/thread snapshots,
complete integer-nanosecond latency frequencies, counts and checked-reply
counts by command kind. Setup, preload, catalog initialization, cold/warmup,
history and idle, verification, close and normal reopen are included. Histogram
materialization and phase sample-Vec preallocation are outside individual phase
clocks and inside the full driver lifecycle. Embedded hot RSS/PSS includes the
driver's variable sample capacity. It cannot by itself identify product cache
occupancy: compare open/preload/history snapshots together with
`retained_samples_bytes`. TCP keeps server and driver snapshots separate.
Driver fixture/sample storage remains visible; reported process memory is not
asserted to be cache-only allocation.

Embedded CPU belongs to one process. TCP reports driver and server clocks
separately and their sum once. The outer cell records runner CPU plus waited
children CPU, including start/stop/reopen; its RUSAGE_CHILDREN total already
contains the driver and server and is not added to their inner clocks again.
The analyzer checks the outer wall and CPU envelope against inner observations.

Public-command and successful-Lua denominators are separate. Dividing the
entire mixed-work CPU by successful Lua acknowledgments is explicitly an
amortized mixed-work metric, not isolated Lua execution CPU. Quantiles are
recomputed by nearest rank from every frequency. The 10,000-command floor
applies to the overall measured distribution; each command subtype reports
its own count and a descriptive-only P99 when below that floor.

Write/Sync normal reopen must reproduce the acknowledged native counter.
Embedded additionally reads the native store directly; TCP retains the actual
public GET reply and verified normal server shutdown. These checks do not turn
Write acknowledgments into fsync or establish power-loss recovery.

## Files and verification status

`lua_cache_analyze.py` checks the immutable protocol, plan/order, actual runtime
and common-oracle receipts, every phase and histogram, terminal values, normal
shutdown/reopen, all six pairs and complete A/A gating. Partial rows remain
visible and block execution approval. Combined analysis checks A/A completion
precedes A/B start and that the parent ELF did not change between panels.

`test_lua_cache_study.py` contains synthetic evidence controls only: malformed
histograms, missing tails, incorrect denominators, missing preloads/history,
double-counted CPU, weakened windows, dropped replies, changed identities,
failed close/reopen, incomplete panels and retained adverse pairs. Passing
these controls is not a product build, runtime test or performance result.
No Rust build or product process is launched by the analyzer or controls.
