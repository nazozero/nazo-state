# Independent external-harness semantic review

Reviewer: `p_checkpoint` agent. This is a source and contract review, separate
from the harness author's implementation and smoke execution. The reviewer did
not edit the benchmark or execute a performance matrix. The production retirement
change was a separate assignment; this report does not use its unit tests as
external-engine evidence.

**Verdict: no remaining source/contract blocker found for the explicitly
restricted workloads below, and the final source-bound interface admission
passed all 64 cases.** This is admission to the declared comparison, not a
performance conclusion. The earlier `semantic-smoke.json` contained 50 successful
cases when inspected, but preceded the final maintenance, changing-write and
accounting revisions. It remains earlier-source evidence; the final receipt and
ELF binding below qualify the reviewed bytes.

## Reviewed source identity

All paths are relative to the repository root. These hashes bind this review to
the inspected bytes; later semantic edits require a diff review.

| Source | SHA-256 |
| --- | --- |
| `research/42-complete-engine-round8/bench/src/main.rs` | `b873fb7386a3b99b66017cecae877cf4506a7dbfe977ef4993f42287a18fef84` |
| `research/42-complete-engine-round8/bench/src/config.rs` | `1bb4b81db246aa6c90d61302bd962306a5ec026a2b08f0ff5237b50652bde5bf` |
| `research/42-complete-engine-round8/bench/src/engines.rs` | `e67b13a08a73b814f841757315681d04a6efcdf64f98ba80dba53546eb25bfb8` |
| `research/42-complete-engine-round8/bench/src/resp.rs` | `b2327535505a35f5969e6df00821b1d27d48f4543cb862042c6c1ede36732125` |
| `benchmarks/src/kevy_reference.rs` | `26e3b6f22cceead5a19ed4c80d06fa1cb2e2787e3d08746b39c6e47493eb4c2f` |
| `benchmarks/src/resources.rs` | `ae7275299d1846bbeb00bbc772f321bfa347a5eda836e0f4089b8ce8c33360ae` |
| `research/42-complete-engine-round8/bench/Cargo.toml` | `a9aa06332f2d38504e9203f6767d667c463d2476e40f241f25aa9843089e1969` |
| `research/42-complete-engine-round8/bench/Cargo.lock` | `4b9dda62f12e45ba028e9e57eda368f5fba05c57e40754feb2ef8a1df69c516d` |

The Baseline module hashes to
`802e96bfd78dec73ecac30f5ab4984721fe6d3fad225a05a4766ab3f65a3dfd4` and exactly
matches the unchanged Baseline `src/store.rs`. The F7 module
`audit/control_store.rs` hashes to
`6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9` and exactly
matches the `ac8f724` source. These are actual source controls, not names assigned
to variants of the current implementation.

## Findings corrected before this verdict

1. **Unavailable server CPU was silently counted as zero.** The final code rejects
   a server-backed run when either required CPU endpoint is unavailable. Required
   endpoint RSS/PSS is also checked. No completed operations is an error. An
   unavailable metric cannot become a favorable zero-valued result.
2. **An already-exited child could be called a clean shutdown.** `clean_stop`
   now rejects any unexpected prior exit and checks the requested shutdown's exit
   status. Reopen, settings, serialization, RESP and snapshot errors propagate.
3. **Embedded maintenance completion was outside the charged phase.** Maintenance
   now joins the same ready/go barrier, stops after load completion, and is joined
   before ending process CPU accounting. Wall time includes its completion tail.
   Warmup and measurement use separate maintenance threads and counters.
4. **Requested server identity and maintenance settings lacked complete checks.**
   INFO `process_id` must equal the owned child PID before script loading or data
   initialization. CONFIG GET checks `io-threads` and `hz` as well as the existing
   AOF and memory policies. TTL cases reject disabled embedded maintenance.
5. **A nominal 50:50 label hid actual completed operation classes.** Results now
   include worker IDs and completed read, write, churn-pair and transaction counts.
   The four classes partition completed logical operations. RNG-selected mixed
   work remains stochastic; assess the observed ratio, not only the workload name.
6. **Repeated writes were too easy to describe as continuously changing values.**
   Ordinary `write` is explicitly the idempotent version-one overwrite control.
   `changing_write` is a separate single-owner-per-key alternating-value control.
   Its terminal `changed_keys` count now uses parity rather than nonzero write count.
7. **AOF replay readiness was mistaken for an execution failure.** The first final
   admission attempt reached Redis durable reopen after 52 passing cases and
   encountered an explicit `LOADING` response to its startup PING. The corrected
   startup loop retries that state and connection establishment only, checking
   the child and startup deadline; other PING errors still fail. It introduces
   no workload or write retry. The superseded attempt is retained in
   `bench/qualification-loading-failure.json.gz` and explained in
   `bench/QUALIFICATION_FIX.md`.
8. **Automatic AOF rewrite could escape direct-server resource accounting.**
   The final startup explicitly sets `auto-aof-rewrite-percentage 0` and requires
   its CONFIG GET readback to be zero. This narrows the durable comparison to
   append-only synchronous writes without automatic compaction, matching Nazo's
   unused explicit checkpoint and Kevy's manual-maintenance/no-tick write paths.
   The preceding 64-case qualification remains separately retained with its old
   source and ELF; a new complete 64-case qualification binds this final change.

The author implemented these changes. This reviewer reread the resulting code;
this list does not claim that every error branch was dynamically fault-injected.

## Transaction contract and routing

One tx2 operation updates two adjacent, distinct existing keys by +1 and -1.
Configuration requires at least two keys. Nazo/Baseline/F7 use the real declared
two-key transaction, whose complete affected guard set is held through publication;
the adapter does not replace it with two individual updates. Physical shard
coincidence is possible under the randomized hash, but differing shards remain
covered by the same API.

Kevy uses `atomic` only when configured with one shard and `atomic_all_shards`
otherwise. The pinned Kevy 7.0.0 source was directly inspected: `ops_atomic_all.rs`
acquires every shard write guard in shard order, invokes the body, then commits
before the context/guards end. Its `incr_by` routes through that guarded context.
The harness does not exploit the cheaper but incorrect shard-zero-only API for
a multiple-shard store. Redis/Valkey execute both increments within one preloaded
Lua script, not two separately interleavable commands.

All transaction inputs in this finite workload are valid small integers. Thus the
comparison covers successful isolated arithmetic. It does not equate generic
callback panic, I/O-error rollback, crash atomicity or external effects. The final
per-key net-delta oracle checks routing and lost/duplicated net effects; terminal
state alone does not prove every intermediate observation was atomic. Source
inspection and the stores' separate concurrency tests supply a different kind of
evidence and must remain labelled as such.

## Terminal state and concurrent churn

The dataset has distinct keys and different complete payloads for each key and
version. Prefill establishes version zero. Ordinary write, mixed-write and churn
record a per-key touched bit only after the complete operation succeeds. Worker
bits and warmup bits are ORed. All successful writes of that class set version
one, so the final expected value is independent of their interleaving.

Churn is explicitly GETDEL followed by TTL SET, with both calls counted as one
logical pair. A concurrent worker may remove the same key during another worker's
gap; None from GETDEL is therefore accepted, while any returned value is checked.
After every successful pair has completed, a key cannot remain absent: the last
GETDEL affecting it has its own later SET. The final oracle requiring all keys
is consequently sound for this workload. An interrupted or errored pair fails
the whole run rather than being hidden as an admissible race.

For `changing_write`, worker r owns the residue class `r mod threads`. The formula
for its owned-key count enumerates exactly that class; `keys >= threads` prevents
empty classes. No two workers write the same key. The next version is the parity
of warmup count plus this worker's local count plus one. Counts advance only after
success, merge by addition, and carry across the warmup/measurement boundary. The
final oracle checks count parity against every complete payload. This exercises
actual state changes without adding a shared oracle lock, but must not be reported
as a multiple-writer same-key contention workload or as a full history proof.

Normal read passes consume length and both payload endpoints. A corrupted middle
byte can pass that fingerprint; the verification pass and full terminal scan
check all bytes. The retained negative tests explicitly expose that boundary and
reject a no-op initial overwrite and wrong-key transaction deltas. Do not describe
the timed fingerprint as a complete payload checksum.

## Timing, operation counts and resources

Workers have a common start/deadline and finish complete operations. Clock checks
every 64 loop iterations may overshoot the requested duration. Throughput divides
all completed logical operations by at least the last worker's actual completion,
and includes the embedded maintenance completion tail where present. It does not
count a longer run's work against only the requested duration.

Pipeline read/write counts each successful command but measures latency for the
whole batch. It is separately labelled and cannot be converted to individual
request P99 by dividing by pipeline depth. Tx2 is one transaction; churn is one
GETDEL+SET pair. Those classes cannot be silently compared as one equal-cost command.

Process CPU brackets the active phase before histogram merge and the final
oracle. It includes harness work, resource sampling, result delivery and embedded
maintenance. Worker CPU is retained separately. Server CPU comes from process tick
differences and is included in total CPU/op; its interval includes server background
work observed between those endpoints. A server cron tail is not synchronously
joined like the embedded maintenance thread, and the final contract states that
distinction. Missing resource endpoints fail rather than becoming zero.

Actual read/write class counts must accompany mixed comparisons. CPU/op uses the
same completed-operation denominator; mean CPU cores is useful only alongside
throughput. Saturated closed-loop comparisons do not establish lower CPU at a
common offered request rate. The generator control is not subtracted from results.

RSS/PSS includes the dataset, per-worker delta arrays, runtime, allocator retention
and engine, plus the direct server process. Sampling is not an exact allocator
census. Arbitrary descendants/page cache are not included: an AOF rewrite child
would need explicit process-tree evidence before a complete memory claim. The
final declared durable tier disables automatic server AOF rewriting, removing
that automatic child from this workload without claiming process-tree accounting.

Throughput passes have no latency observations. Empty histogram values are not
measured zero-nanosecond latency. Use the separate latency pass, its sample count
and the eligible `p999_ns` field; `p999_raw_ns` with fewer than 100,000 observations
does not satisfy the campaign's P99.9 gate. All these latencies are closed-loop
service/batch times, not open-arrival queueing SLO guarantees.

The final source additionally exports every nonempty bucket of the pooled HDR
histogram as `[inclusive_bucket_upper_ns, count]`, with three significant digits.
This allocation/serialization is after the CPU and wall endpoints. Buckets
retain the histogram's quantized distribution, so pooled P95/P99/P99.9 can be
recomputed by cumulative counts; they are not raw per-operation timings. The
final admission script checks bucket counts and recomputes those quantiles,
including four dedicated latency cases. The final 64-case receipt records those
checks as passed. These short admission samples are not performance observations;
in particular the Redis/Valkey admission latency counts of 1,344 and 1,280 do not
satisfy the campaign's P99.9 sample gate.

## TTL and persistence boundaries

TTL comparison deliberately keeps every value safely live, with a configured
margin beyond warmup and observation. Native exact monotonic deadlines and the
other engines' clock/deadline representations therefore share the tested live
predicate; this does not establish matching expiration-boundary or reclamation
semantics. Unexpected expiry fails the run. Native sweep and Kevy tick plus
expired-event draining are charged; servers retain their own active expiry.

Durable modes accept successful byte writes only. Baseline/F7/generator durable
modes and durable tx2 are rejected. Native DurableStore, Kevy's Always policy and
server AOF/always settings remain explicit. Server settings are read back, and an
unexpected response or different effective value fails. Fresh per-run directories
are reopened without reinitialization, and the complete terminal oracle is reused.

Automatic compaction is outside this final append-only durable tier. Nazo's
checkpoint API is not invoked. The pinned Kevy 7.0.0 `reaper.rs` directly returns
no background thread for Manual mode; its automatic rewrite calls occur in the
background reaper and `store_tick.rs`. The adapter configures Manual mode and
the allowed durable write workloads do not execute `tick`. Thus Kevy's product
default rewrite policy is present but inactive here. Redis/Valkey explicitly set
and read back automatic AOF rewrite percentage zero. This is a workload-level
no-compaction comparison, not evidence of equal long-run compaction behavior.

Kevy's explicit final sync and server clean shutdown can make later reopen succeed
even if an earlier response-time durability property were defective. Therefore
clean reopen is not evidence of sync-before-ack, process-kill survival or power-loss
survival. The current harness appropriately narrows its claim; the pinned source
and existing fault tests remain separate evidence. Nazo's and peers' complete I/O
failure/publication contracts are not claimed equivalent by this workload.

## Completed final admission

The reviewer read `bench/build-final.json` and `bench/qualification-final.json`.
The build's complete `source_before` and `source_after` maps match each other and
the qualification's input map. Its main/engines hashes match this report. The
qualification has all 64 planned cases, every exit status is zero, and every
case records the terminal oracle and histogram-bucket recomputation checks.
Coverage is 48 memory cases, eight durable write/changed-write cases, four server
pipeline cases and four latency cases. Warmup is enabled, so changed-write
parity crosses its boundary. Embedded TTL/churn cases check maintenance execution
and completion within the reported wall interval. All eight durable reopen
oracles pass. All 26 server-backed cases record the required automatic-rewrite
percentage zero. The build receipt also records successful strict Clippy and the
oracle-test command, using pinned Rust 1.100.0.

- Qualification SHA-256:
  `c657c5b7b55b836d8de87387c46aac536b224d988de0a1aeca89f5b371264a25`.
- Release ELF:
  `/tmp/nazo42-r8-external-target/release/nazo-complete-r8-bench`.
- Release ELF SHA-256 in both receipts:
  `eecf462bc55ace653be0c1639999e5ba80f1b20a8686bb4d5ca05bec9e1587b4`.

The earlier 52-pass/LOADING failure remains retained with its old source and ELF.
The intervening successful 64-case run with automatic rewrite still enabled is
retained in `bench/qualification-before-appendonly.json` and
`bench/build-before-appendonly.json`, with `sources-before-appendonly.tar.gz`.
This admission does not authorize a universal winner claim or reuse of a different
executable under these source hashes. Process-SIGKILL durability is assessed by
the separate `crash/` checker and must not be inferred from these clean reopens.
