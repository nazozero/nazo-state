# D: reactor-local completion count, prospective complete-lifecycle study

This research branch continues the pending study. It makes **no production change**
and asserts no performance result before a recorded run. The frozen comparison is
`e87a0011000a51d958f6ed5e1c817c24e2a9faba` →
`d5d228eece661e71526b4154a62ac390d3458260`: reactor +10/−1 and its source manifest.
Both preserve eager worker/queue creation, wake handling and Permit ownership.
Neither the old lazy chain nor another Lua optimization is included.

## Prospective panel

`tools/redis_compat/completion_protocol.json` is the machine-readable declaration.
The common O3 runtime is compiled with defaults enabled plus the same explicit
`sentinel,vector,timeseries,probabilistic` capabilities. Actual server, core,
omnilua and lua-stdlib artifact features are checked, including JSON, Search,
persistence and the unconditional capabilities of these two frozen source trees.
This is a complete product build at that source version; it is not an all-features
claim or a default ThinLTO/CGU1 performance claim. The profile is O3, LTO off,
debug0, CGU128. Both arms use the same absolute source/target paths and independent
retained targets. Compilation and correctness execution finish before measurement.

Before timing, both exact public completion tests execute on **both** optimized
builds. Actual test listing, one-test outcome, machine-code options, runtime rlib
paths/bytes/hashes and product ELF identity are checked. These common tests cover
RESP2/3, Memory/Write/Sync, ordinary successful requests, function libraries,
normal QUIT and SHUTDOWN NOW/exit0/reopen. These two exact tests do not cover Lua
error replies or read-only rejection. They do not prove physical power-loss
behavior or instrument the internal pending count.

Thirty main cases are Embedded/TCP × Memory/Write/Sync × GET, EVAL constant,
EVALSHA loop, FCALL constant and FCALL native calls. Six balanced AB/BA pairs per
case run at least five seconds and at least 1,000 acknowledged samples. Each cell
uses a fresh driver and, for TCP, a fresh server. Public setup, first command,
warmup and steady state remain separate. Lifecycle memory/thread snapshots occur
outside the request timers. A cold command is one observation per process,
never a cold P99. Fewer than 10,000 samples makes P99 descriptive even when the
1,000-sample execution minimum is satisfied.

A separate six-case TCP interference panel covers RESP2/3 × Memory/Write/Sync.
One ordinary GET connection and one EVAL connection run concurrently against the
same server. The Lua source performs a 256-iteration sum and an acknowledged INCR
on a different key. Two driver threads share a start/deadline and continue until
both have satisfied the duration/sample requirements. Every reply and both final
values are checked. Exact latency samples are converted to histograms only after
both lanes and CPU/memory observations finish. Server CPU and whole-driver CPU
are reported separately; their combined denominator is **all** acknowledged
GET + EVAL operations, never one lane's count. Their totals are not attributed to
one lane. Threads are driver instrumentation, not product worker-count evidence.

No-Lua startup has 72 observations per panel: two paths × three modes × six
balanced pairs. Embedded store/runtime/connect/first PING/connection close/runtime
close have separate timings. TCP uses spawn through public PING readiness and
normal public shutdown. Whole subprocess duration includes residual process/store
teardown. Memory/CPU/thread observations remain labeled by their real scopes.

The 432 A/A cells (360 main + 72 concurrent) all precede any of the 432 A/B cells.
Every prospective throughput and CPU ratio uses the inherited ±5% A/A bounds;
P99 uses ±15%. The concurrent gate applies to both lane throughput/P99 and to
server and combined process CPU per total operation. All six pairs and every
outlier remain in the data. A failed A/A gate ends the study as inconclusive;
there is no threshold change, subtraction, tail deletion or rerun selection.
Startup is retained as a lifecycle diagnostic, not a new undeclared A/A gate.

## Persistence and boundaries

The driver validates the terminal state after every hot window. Embedded durable
runs additionally use the inherited native reopen checks. Concurrent TCP durable
runs perform public normal shutdown, reopen the same directory and compare both
acknowledged terminal values before another normal shutdown. Main TCP's inherited
adapter startup/termination record is separate from its common normal-reopen
oracle; it must not be described as per-window normal-reopen verification.
No TTL, ACK, script-error, atomicity or durability contract is relaxed. The
completed public-positive gates do not substitute for an unexecuted error test.
Both launched lane handles are joined before a normal lane error/panic is
propagated. Thread creation or unreleased start-barrier failure remains an outer
process failure, bounded by the runner timeout and owned-server cleanup; this
driver does not claim internally recovered allocation or thread-creation failure.

Concurrent clients do not by themselves prove internal `pending > 1`. Public
functionality and actual request results are evidence; internal queue claims need
separate instrumentation. This serial single-connection main panel and two-lane
interference panel do not claim maximum pipelined server capacity or long-run
allocator stability. No forced GC, allocator trim or page-cache eviction is used.

## Execution and evidence

Only `research/pr158-session-d-completion-study-20261211` push or explicit workflow
dispatch starts `.github/workflows/d-completion-count-performance.yml`. It uses one
isolated GitHub-hosted runner, a nonblocking experiment lock, disjoint server and
driver CPU affinity sets and a 180-minute ceiling. Both product builds precede
all runtime measurements; no compilation overlaps the load.

The artifact retains both measured ELF sets, actual compiler invocations, frozen
identities, all original build/test/server/driver logs, exact histograms, source
support files, startup observations, host pressure/steal diagnostics, phase
results and unsuccessful gates. `include-hidden-files` is explicit. Original data
is append-only; tools refuse existing output/data directories. The tiny Python
controls use constructed evidence and never run a database product. They reject
missing tails, false P99 claims, CPU misaccounting, missing phases, altered source,
lost acknowledged writes, early shutdown and missing/duplicate paired records.

The study and analysis are reviewable source until a completed actual run. A is
responsible for any eventual integration; this branch does not update #158's head.
