# C / #75 / Round 81 — isolate durable execution from independent reads

**Decision: retain the corrected inline default; preserve the isolated lane as an opt-in research candidate, not a production promotion.** The new candidate removes the reactor dependency for nonconflicting GET/STRLEN/single-key EXISTS without changing journal/ACK/failure semantics. It substantially lowers cold-read tail latency, but does not deliver an overall CPU or write-throughput win.

Source: [957598de537079f633c6b1d192f3ae6cdb7dc349](https://github.com/nazozero/nazo-state/commit/957598de537079f633c6b1d192f3ae6cdb7dc349). Base service: fc14d56a; accepted earlier correctness review: 75ea8f0d. The branch inherits d7277dd6's evidence and adds no dependent-command batching. Production reference remains af3f425; no main merge. All new candidate checks below are author-run, not independent acceptance.

| Observation | Baseline | Isolated candidate | Conclusion |
|---|---:|---:|---|
| Held real sync, 24 controls / 2 sites, cold reads before release | 0/32 | 30–32/32 | Execution dependency removed; every remaining cold key had an observed failed read-lock attempt |
| Open cold GET TCP P99.9, A median | 44.556 ms | 1.839 ms | Improved in all 3 pairs |
| Open cold GET TCP P99.9, B median | 14.017 ms | 2.067 ms | Improved in all 3 pairs |
| Open server CPU/op, paired candidate/base A / B | 1 | 1.804 / 1.886 | Worse in all 6 pairs |
| Open total client+server CPU/op, paired A / B | 1 | 1.608 / 1.623 | Worse; actual writer completion count differs, so this is deployment cost at fixed read arrival rate |
| Fixed same-key write throughput / server CPU, A paired | 1 / 1 | 0.969 / 1.061 | Throughput and CPU worse in all 3 pairs |
| Fixed independent write throughput / server CPU, B paired | 1 / 1 | 0.975 / 1.104 | Throughput wins 1/3; CPU wins 0/3 |
| Real syncs for 1,024 writes, all 8 count processes | 1,024 | 1,024 | No barrier reduction |

Full seven-metric tables, paired ranges, RSS/PSS, end-to-end vs TCP/generator tails and lifecycle costs: [TABLES.md](TABLES.md). All rows: [evidence](evidence). Exact commands: [REPRODUCE.md](REPRODUCE.md). Checks/source integrity: [CHECKS.md](CHECKS.md), [SOURCE_SHA256SUMS](SOURCE_SHA256SUMS).

The final open panel offered 720,000 cold reads per arm across both sites; baseline refused 529, candidate zero. This is a targeted fixed-rate panel, not a maximum-capacity or long-endurance qualification. Pipeline latency remains queue-inclusive; for example the A median-of-round P99.9 rises 260.522→329.215 ms, while its paired-ratio median is 0.996 with range 0.912–1.264. Both summaries are retained to avoid hiding the unstable tail.

Independent coordination: F's [34b21e22](https://github.com/nazozero/nazo-state/commit/34b21e22) dynamic read result is inherited but not integrated. F confirmed the new single-key try_read and read_many_dyn do not conflict; repeated/multi-key EXISTS still goes to the serial lane and cannot be implemented as unrelated try_read calls ([handoff](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7315852674)). S's c6fd3fb4 and d7277dd6 dependent-command error counterexamples remain binding. U's 119000e5 one-hour results apply only to its earlier Memory service, not to this candidate.

## Minimum candidate and necessary dependencies

The core synchronous API holds a target shard write guard through encoding, journal synchronization and publication. A reactor calling that API cannot process another connection. Moving the call to a worker frees the reactor, but a subsequent blocking read of that shard can stall it again. Therefore this candidate changes both execution ownership and how reactor reads acquire a guard.

One serial durable lane owns an entire Connection while executing exactly one original command. Request bytes, parser and reply allocation move with it; there is no owned command copy, speculative suffix, detached ACK or response reordering. All mutations, compound TTL operations, multi-key EXISTS and maintenance stay in this lane. Its command interpreter, journal, original transaction frames, sync-before-publish and poison policy are unchanged. A failure still closes that connection before admitting its suffix. Other connections cannot mutate between GETDEL's preflight and take. Concurrent reactor reads introduce no such mutation.

GET, STRLEN and single-key EXISTS run on the reactor using a new optional PreparedRead::try_read / DurablePreparedRead::try_read. It attempts the actual read guard, evaluates TTL after acquisition, and checks durable health under the guard; a failed attempt invokes no callback. No probe-then-blocking-read race or precomputed key is used. Same-key and unrelated-key/same-shard conflicts remain parked until durable completion. This does not eliminate physical shard false sharing. Multi-key reads and TTL queries conservatively remain on the serial lane; F's separate dynamic interface is not preempted.

The reactor owns the connection limit, receive/reply bounds and pending indices. One task and one completion mailbox each have capacity one. Moving a Connection does not allocate an extra connection slot; in-flight slots cannot be reused. Ready/wait indices are deduplicated and cleared before slot reuse. A due sweep obtains the next lane turn and missed ticks coalesce. Storage stalls do not create an unbounded backlog or a new cancellation/timeout guarantee. Panic in the durable lane fails the process closed. A disconnected admitted command may commit without an ACK, as before.

There is no ordinary executor pool and no configurable worker count. Both service threads inherit the same single-CPU affinity. Feature `io-isolation` enables the candidate only for Sync service; Memory service still uses the original single reactor and no lane/queue/eventfd. Core `nonblocking-read` adds methods without changing fields or existing read/mutation implementations. The default build remains the corrected inline service.

## Registration refinement and evidence boundaries

The first runnable candidate used EPOLLONESHOT. Its screen is retained separately. Normal GET then required a MOD syscall after each response. The refined candidate uses level readiness and removes interest only while a connection is parked or owned by the durable lane. Existing ready sockets need no repeated registration unless their read/write interest changes. `study` retains the one-shot variant for a same-ELF syscall-count control, never as a new production knob.

Controlled held-sync runs use the unchanged real fdatasync gate. Four writer connections are submitted before 32 cold GETs. Study traces report actual failed try_read attempts, permitting the remaining held reads to be classified as observed lock conflicts rather than inferred scheduling/cache effects. No write ACK or same-key GET may complete before the held real synchronization. Success and reported EIO both reopen the actual directory and verify the original failure suffix contract. Additional tests cover half-close, RST during an admitted write, SIGKILL before synchronization, poison propagation, exact TTL, native oversized values, client protocol behavior, bounded peers and slow-reader backpressure.

The paired deployment runs compare separately built fc14d56a and the candidate using Rust 1.100.0, Edition 2024, release, thin LTO and one codegen unit. Both use ordinary safe randomized hashes, 64 shards, original WAL and one server CPU; no seed/key-routing selection or modified storage guarantee. Count/fault/syscall diagnostics are separate from normal performance processes. Primary timing files record the ELF and client-script SHA-256.

Fixed-work Pipeline64 runs use 100,352 commands and three balanced pairs. The response interval begins at each batch's common send and ends at client decode; it includes queueing, protocol, journal and scheduling. Open GET arrivals are independent at 5,000/s, with a FIFO cap of 128; offered, refused, completed, generator delay, TCP segment and schedule-to-response delay are separate. Completed writer commands and writer CPU are not hidden in the denominator. At least 100,000 completed samples are required for a qualified P99.9. No engine-only latency is inferred by subtracting quantiles.

All service threads, the load controller/sampler and writer process are counted. RSS/PSS and kernel queued TCP payload are reported separately; sampled payload is not a full kernel socket-memory measurement. Steady-window CPU is not mislabeled as lifecycle CPU: a separate paired supplement counts directory creation, process startup, setup, validation and teardown using process CPU and child rusage. It excludes TIME_WAIT wall duration; U's 119000e5 lifecycle/one-hour evidence remains attached to its own 49d1cd59 Memory candidate, not to this Sync candidate.

## Causal result and smallest justified next step

The same-ELF held-sync control establishes causality: the reactor can keep serving cold reads while the serial lane remains inside a real synchronization. Actual failed try_read traces identify the unserved keys' guard dependency. The guard spans encoding, journal I/O and publish in the unchanged core. This experiment does not establish arbitrary duration bounds or eliminate same-shard false sharing.

Software counts explain concrete added work. Across three 5-second diagnostics, median epoll_wait calls rise 3,440→28,235 and voluntary context switches 10,647→41,600; median recv calls rise 1,790→24,708. Baseline's blocked reactor naturally accumulates GETs; the candidate answers them more promptly and performs more separate receive/send cycles. In addition, every durable command transfers ownership to/from the lane and notifies completion. Neither delta is a hardware-cache attribution, and the mixed-load counts cannot assign an exact fraction of CPU to each cause.

A narrow same-ELF refinement is retained: 4,096 sequential GETs require 4,096 EPOLL_CTL_MOD in the initial one-shot design and zero in the final level design. This removes avoidable registration work without waiting to batch. Yet the final fixed-write pairs still pay 6.1% / 10.4% median extra server CPU, and open deployment cost remains higher.

Do not enlarge the pool, fuse ordered writes, add an active batching delay or weaken ACK. The next justified work, if separately commissioned, is to isolate the remaining ownership-transfer/completion cost from the cost of finer TCP service under a matched request/response cadence, then test whether already-ready work can share notifications without sharing failure admission. No new prepare/publish core protocol is justified by these data alone. Retain the corrected inline default until a candidate demonstrates the required resource/latency tradeoff and receives independent correctness review.

No existing journal format, retention, recovery code, or native memory data layout is changed. Core additions are opt-in methods only. New code comprises the serial service reactor and the optional nonblocking read API; existing data representation and synchronous commit implementation remain authoritative. Independent review of this new scheduling boundary is still required before promotion.
