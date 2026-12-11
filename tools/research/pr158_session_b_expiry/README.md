# Session B: bounded TTL-read cost study

This is a new study, independent of the already frozen pop/skip and LINDEX
studies. It does not alter their harnesses or in-flight data. Session A owns
integration into PR #158; this branch never updates main or the integration
branch. This source plan and existing correctness gates are not a performance
acceptance result.

## Immutable sources and build contract

| Role | Commit | Tree |
| --- | --- | --- |
| Common semantic-test parent | `9ee80777607ba48f176e9b6efa218a2a758fbed9` | `6b2a3b48ae625b79ca028c907ebabbf6a640fa4e` |
| Initial-read clock witness | `6ddee5f4b3c8dbe3f65d0071f004bbb758077ecf` | `e0bb422153085b7fe16f3daf103a7b6a64ab8051` |

Both derive from B's ab91 native-cost tree. Only the candidate changes the
first shared-read observations in read_routed and snapshot_value. The read
result ABI, layout, lock transition, writer-side relookup, actual-time check,
expiry policy, mutations and physical reclaim notification remain governed
by those immutable product sources. This study does not establish a fix for
permanent-hit GET regressions merely by finding a faster miss case.

The complete default service is built on one private source path and target:
Rust 1.100.0, O3, LTO off, debug 0, codegen-units 128, jobs 2. Actual Cargo
feature closure and artifact profiles must match both roles. The builder,
Rust wire client and wire supervisor are byte-identical to the first study.
The existing timing loops, CPU clocks, histogram definitions, pair balancing,
summary functions and artifact checks remain in use. New workload fixtures,
case catalogs, orchestration refs and explanatory text are local to this
new directory. Default-core embedding is not tested by this full-feature
study and remains a separate interpretation boundary.

## Declared bounded matrix

Each performance case runs four same-ELF A/A pairs immediately before six
A/B pairs, with 400 ms requested intervals and fixed seed 158. Per-case
ordering is balanced: two each direction in A/A, three each in A/B. All work
within the runner is serial. Source/build inputs and original failures are
retained; no ratio is adjusted by A/A noise or removed for being unfavorable.

| Panel | Cases | Shards / key population |
| --- | ---: | --- |
| Native expiry targets and controls | 8 | Explicit one shard; 64 keys per category |
| Native ordinary controls | 4 | Existing 256-shard GET, SET, mixed50 and queue8 |
| TCP Memory | 6 | Unmodified service default; 8 keys per category |
| TCP Write | 6 | Same fixture; measured work is read-only |
| TCP Sync | 6 | Same fixture; measured work is read-only |

Total: **600 performance cells**, **16 separate allocation-diagnostic cells**,
and **3 candidate RESP2/3 correctness exercises**. Requested timing intervals
sum to 243.2 seconds; whole builds, setup, validation and recovery add elapsed
time. The 52-minute monotonic budget and 55-minute job timeout fail explicitly
rather than silently truncate the case catalog. Allocation counters use a
separate instrumented executable, one pair per case; its timings are not used
as ordinary performance measurements.

Native expiry scenarios are:

- Missing short keys in the same single shard and hint bank as live TTL rows.
- Missing short keys with no TTL rows anywhere in the store.
- Permanent short-key hits in the TTL-populated shard.
- Live TTL short-key hits.
- Alternating live-TTL hits and missing reads (one GET per cycle).
- A borrowed two-key read_many_all snapshot: live TTL followed by missing.
- Missing long keys in the same single shard and bank as live TTL rows.
- Live TTL long-key hits.

All values are 32 bytes. Ordinary single reads use the Native owned GET API;
the explicit many-key case uses the public borrowed snapshot API. The latter
counts one API call per cycle, not two commands. Fixture values, all known
missing keys and exact live deadlines are checked after timing. Targets keep
one explicit shard to guarantee the intended hint region; ordinary controls
retain the original 256 shards. This does not establish multithreaded
contention or a shard-count optimum.

TCP scenarios are GET missing after TTL deletion, GET missing without TTL,
permanent GET, live TTL GET, GET-hit+GET-miss cycles, and MGET(live TTL, missing).
The frozen service CLI has no shard-count option. Its existing default is 8
when available_parallelism is one and 256 otherwise. The service is pinned
to one allowed CPU; the declared default is inferred from immutable source,
not directly introspected. No product option or shard behavior is changed.

TCP deliberately uses keys longer than the frozen SHORT_KEY=16 boundary.
For stale-miss, mixed and MGET, each absent key itself first receives SET PXAT
with a far-future absolute deadline, then an ordinary DEL. DEL does not clear
the corresponding long deadline summary; long hints are recomputed only by a
due scan. This differs from short-bank idle-deadline-arena reclamation, which
can cause a future hint to be revisited after the arena becomes idle. No
fixture disables expiry, mutates internal state, or issues FLUSH. The raw
record still says hint_coverage_verified=false: private hint bits are not
observed from TCP. Results are actual long-key TTL/stale-namespace workloads;
no claim is made that arbitrary live seed keys share each absent key's shard.

TCP cycles rotate eight keys inside each P16 batch. GET-hit+GET-miss contains
32 commands per batch; the other cases contain 16 commands, including MGET's
two-key command. The Native and TCP mixed fixtures therefore have distinct
cycle accounting. Their absolute throughputs and latencies must not be pooled.

Setup uses only small fixtures (at most 48 acknowledged writes for eight
keys per category) and all original functionality remains enabled. Every
response byte is validated by the Rust wire client against fixture-derived
RESP2 bytes. No observed reply is used to seed an expected wire template.
Before and after timing, every known key is checked via exact GET, DUMP,
absolute expiry, NO-EVICT and DBSIZE. Missing keys must remain absent. Write
and Sync then SIGKILL the process after acknowledged operations, reopen the
same ordinary store and compare the complete state. These tests concern
read performance on persistent backends and process-crash recovery, not sync
write throughput or power-loss testing.

Candidate correctness retains the original zset/list/WATCH/metadata exercise
and adds live-TTL→missing→permanent MGET sequences and repeated missing reads
under RESP2 and RESP3. The common product unit oracle is independently frozen
in both source trees. Successful stores are cleaned; failures retain their
store-local text logs and response observations.

## Interpretation and remaining validation

Native batch size is 1; TCP pipeline is 16. P99 remains a closed-loop whole
cycle/batch histogram upper bound, never divided into individual-command P99.
Native CPU includes the driver and response checking. TCP server CPU is
sampled separately at the existing ready/finished barriers. All memory
figures keep the original process-level scope. Allocation request totals do
not mean live memory or bytes copied.

A/A bounds remain ±5% for throughput/CPU and ±15% for P99, with four valid
ratios and adequate tail samples. An inconclusive A/A panel still produces
all A/B observations. Per-case checks, all six A/B pairs, cap flags, samples,
controls and exact source identity must be assessed before adoption. A faster
miss cannot cancel a stable regression in permanent or live-TTL hits.

At handoff this new workload code has only AST, rustfmt and plan-only checks.
It has not been compiled or exercised against a real server. The first remote
run must validate the actual fixtures and preserve any startup, type or wire
oracle failures. Do not transfer prior pop/list preflight results to these
new TTL fixtures.

Inspect the schedule without building or launching subprocesses:

```sh
python3 tools/research/pr158_session_b_expiry/ci_study.py \
  --repo . --output /tmp/session-b-expiry-plan-only --plan-only
```
