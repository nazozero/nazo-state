# C / #75 / Round82 — final I/O-isolation cost ablation

**Decision: close this research direction. Keep the corrected inline default; do not adopt sleep-aware notification or promote the isolated lane.** The isolation benefit from Round81 remains valid, but this final screen finds no new stable combined CPU/tail benefit. F owns the separate integration; no core, production default, WAL, ACK or recovery change is proposed.

Parent: 7c6d99a15e87e1d2996be9b211728c44298c284e; underlying corrected service: fc14d56a; production reference: af3f425. Scope is task20301 only. [Tables](TABLES.md), [individual rounds](evidence), [commands](REPRODUCE.md), [verification](CHECKS.md), [source identity](SOURCE_SHA256SUMS). This checkpoint does not claim independent acceptance.

## New evidence and decision

| Controlled observation | Result | What it establishes |
|---|---:|---|
| Actual 168-byte Connection, local ownership roundtrip | 14.57 ns CPU median [14.36,20.31] | Moving metadata does not copy its allocated receive/reply buffers |
| Same-thread bounded-channel roundtrip, Connection | 124.57 ns [123.39,129.13] | Queue bookkeeping costs more than the local move |
| Same-CPU cross-thread roundtrip, Connection | 2.903 us [2.871,3.107] | Blocking handoff/completion dominates this monolith; token control is 2.917 us |
| Cross-thread + eventfd/epoll completion, Connection | 3.267 us [3.243,3.412] | This complete notification path costs more; the difference is not a primitive-level additive attribution |
| Pure GET, burst1, lane/inline server CPU paired ratio | 0.996 [0.992,1.003] | At matched read arrival cadence, no substantial ordinary-read CPU regression is reproduced |
| Pure GET, burst1 -> already-ready burst64 | inline 5.997 -> 0.867 us; lane 6.012 -> 0.548 us | Receive/send granularity strongly changes deployed cost; this changes the arrival trace, not engine semantics |
| Quiet/lane, mixed burst1, qualified paired total CPU / TCP P99.9 | 1.019 / 1.169 | No combined benefit; only 2 complete-work pairs |
| Quiet/lane, mixed burst64, paired total CPU / TCP P99.9 | 1.044 / 1.150 | No combined benefit; CPU loses all 3 pairs |
| Count control: eventfd writes, burst1 lane -> quiet | 305 -> 218 median | Some completion writes are avoidable (includes maintenance completions) |
| Count control: eventfd writes, burst64 lane -> quiet | 304 -> 304 median | When reactor actually sleeps, the same notifications remain |
| Count control: 200 original Sync INCR | exactly 200 real fdatasync in every one of 18 processes | No synchronization reduction, weakened ACK or command fusion |

The table's service medians and medians of paired ratios are different statistics; the full table retains both and all ranges. Burst64 pure-GET server rankings reverse in one of three pairs. These data do not prove a universal speedup for isolation, or assign all of Round81's mixed-workload overhead to packetization.

Normal panels comprise 12 pure-GET processes at A and 18 mixed processes at B, plus 24 component processes at A. There are 18 separate syscall-count processes. Every normal process offers 120,000 GETs; mixed processes additionally execute exactly 960 ordered Sync INCR. Two normal processes hit the **client's** FIFO admission cap: quiet/burst1/rep1 refuses 14 and inline/burst64/rep2 refuses 1,472. This is not a RESP server rejection or storage error. Both are retained, and their pairs are excluded from equal-completed-work ratios. All received responses, counters and final values pass. The other 28 processes complete all offered work.

## Necessary information versus observed implementation costs

A Connection must have one authoritative execution owner; transferring ownership does not inherently require copying value bytes or allocating another connection. The actual Connection/token controls make a large metadata-copy bottleneck implausible for this measured loop. They do not establish a hardware lower bound, and their durations cannot be added to predict service CPU/op.

The reactor needs completion knowledge before sending the original result or scheduling that connection's next command. A sleeping reactor needs a wake mechanism; an already-running reactor need not receive one eventfd write per completion. The bounded quiet experiment tests exactly that distinction. It retains capacity-one work/completion channels, one serial durable caller, original commands and errors, and immediate ACK eligibility after original Sync completion. It does not speculate, pre-admit a suffix, delay to batch, spin, enlarge a pool or share a command failure boundary.

The implementation arms sleep, rechecks the bounded completion channel, and only writes eventfd when the reactor might block. Once the recheck has obtained a Done, it skips epoll_wait so EINTR cannot discard that owned completion. This is the familiar register-before-check pattern (see the [AtomicWaker contract](https://docs.rs/futures/latest/futures/task/struct.AtomicWaker.html)); no futures dependency or custom queue was added. Tests cover this implementation on the pinned x86_64 toolchain, not a formal proof for arbitrary queues or memory models.

All three modes are in the same ELF **within each site**. lane and quiet share study scaffolding, including the post-poll atomic reset; inline uses the original inline path in that ELF. This is a controlled research comparison, not a bit-identical release-ELF comparison against 7c6d99a. The cost-study feature removes per-command service clock observations in all modes, including the deferred-command double-visit. The optional notification experiment is under study; default and non-study isolated behavior retain their existing contracts.

Independent progress causes naturally finer receive/send cycles under storage pressure. The separate syscall panel observes that work directly. An active batching delay could reduce calls by sacrificing response time, so it was not introduced. These measurements do not prove every scheduling or syscall cost is irreducible. They establish that the concrete removed notification work was too small to justify its added mechanism and did not produce the required combined gain.

## Bounds and retained counterexamples

Both sites use Rust1.100.0, Edition2024, thin LTO/codegen-units1, default safe hashes, 64 shards, loopback TCP, original strong Sync and one guest CPU for all server threads. A tests packetization/components; B tests fixed mixed work. This is **not** a replicated full matrix across sites. Affinity, quota, filesystem, compiler/source and ELF receipts are retained. No new device qualification, PMU inference or physical power-loss claim is made.

TCP latency is client send to decoded response; schedule-to-response also includes generation lateness. Neither is engine-only time. No quantile subtraction infers lock, kernel or execution time. Client CPU includes Python generation, response validation, timing/quantile work and the resource sampler, not an optimized production client. Total RSS/PSS includes the persistent panel controller and forked writer; allocator retention is part of that harness. Server RSS/PSS is separate. Kernel queued payload is sampled, not complete kernel socket allocation.

Whole-process CPU includes creation, setup, validation and teardown, excluding subsequent result serialization and hashing. Component maxrss_kib is inherited cumulative child-rusage high water and is **not** a per-process allocation measurement. Service memory uses its own sampled /proc figures. Each writer has only 960 samples, so its P99.9 is explicitly unqualified/null; GET has at least 100,000 observed samples per normal process. Three short paired rounds establish this bounded rejection decision, not long-duration/max-capacity qualification.

The original error-suffix, uncertain admitted command, shard-conflict and no-shared-sync counterexamples remain binding. Newly rerun held-real-sync gates preserve cold-read progress and no early same-key reply/ACK. New quiet regressions retain TTL, native oversized-value no-mutation, poison/EIO, SIGKILL and disconnect behavior. No unknown cache/scheduler factor is promoted to a proven cause.

**Final adoption:** retain Round81's evidence and its opt-in isolation code as research artifacts; reject this notification refinement for production and stop further I/O-isolation cost tuning under task20301. Preserve the inline default and F's independent integration decision. No new researcher task, production merge or replacement architecture is created.
