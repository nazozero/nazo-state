# A2 source and cost audit for #42

Read-only audit on 2026-12-01 (Asia/Shanghai). No benchmark, compilation, historical revalidation, or GitHub write was performed. The report distinguishes source observations, inherited measurements, and proposed changes.

## Fixed identity and adoption state

- Production baseline: `af3f425c13d345e168eddb91dec60ee53baee237`.
- A1: `925a0e7b12674ee8a19c16886a885c6c44a4b1a5`.
- Public A2 core: `5729c1784b0f0784243f1eed4b6b7be11565305c`; historical tested A2: `7d7c39bd55708e81141c93fc29c9494973ffaa5e`. Their whole tree is reported and remotely fixed as `abab3b0015d479b4c4e67f8185bfdfc4dab54611`.
- PR #69 remains open/draft/unmerged, current head `05972e0732ecd1a3b36aff8f5637c753fd45bc6e`, base `af3f425...`.
- Full local delivery `abf083d2389a39e56c12e282299f1fcd35e727e3` is available at `/workspace/scratch/22b76f2e11e1/nazo-state-a2-delivery`; the remote still lacks the full historical archives. That does not block this source audit.
- Inherited conclusion: optional research API only; no production promotion, no strong-path replacement; A2+S4 and A2+P2 have not been validated.

Primary sources: [PR #69](https://github.com/nazozero/nazo-state/pull/69), [latest #67 delivery checkpoint](https://github.com/nazozero/nazo-state/issues/67#issuecomment-7300586963), [F handoff](https://github.com/nazozero/nazo-state/blob/05972e0732ecd1a3b36aff8f5637c753fd45bc6e/research/optional-durability/F_HANDOFF.md).

## 1. Correct the premise: A2 has not added work to the native Memory core

Direct byte comparison against baseline confirms `src/store.rs` and `src/commit.rs` are unchanged. Current SHA-256:

| File | SHA-256 |
|---|---|
| `src/store.rs` | `42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053` |
| `src/commit.rs` | `f2bfb453b4814b47f85c7d0e4a1f2be35b0ea432eaa49484abde9ab798a280f6` |
| `src/async_store.rs` | `a3493c93524f44d10f5830ae9c285891d02a65d196daed43da00e8fd91ba1460` |
| `src/async_commit.rs` | `1793566218d9c5678125c51f2f3e357ed80b6bbf27dba67f503b270b8daf7f04` |

`AsyncStore` is a separate wrapper containing `Store`, `AsyncCommitter` and an encoding limit (`async_store.rs:104–107`). Native `Store` contains no Async queue, worker, failure check, receipt, mode dispatch, or durability policy. A2 already uses static path isolation at the public type boundary. Turning it into a generic persistence policy would not by itself remove any identified native-memory instruction and could increase code/maintenance cost.

Historical A1 ordinary-memory write/4/64 throughput ratios were 0.894368, 1.386650 and 0.699819; mixed50 ratios were 0.937434, 1.130397 and 0.856219. They remain real negative measurements. They are **not** a causal measurement of added Async per-operation work: each process independently constructed `RandomState`; the benchmark seed controlled workload choice, not hash/shard placement. Four callers had disjoint keys but not necessarily disjoint shards. Candidate and baseline also had different executable layouts. Limited prior disassembly found equal instruction shapes in three native-memory functions, while not establishing whole hot-path machine-code equivalence.

The smallest unresolved causal control is one executable with fixed revisions, a shared `RandomState::clone()` per block, identical key/operation sequences and prefills, recorded key hashes/shard topology, ABBA/reverse order, and same-implementation A/A. This retains the default secure hash. It cannot retroactively repair old records or alone substitute for final deployment acceptance. Source: [REGRESSION_LIMITS.md](https://github.com/nazozero/nazo-state/blob/05972e0732ecd1a3b36aff8f5637c753fd45bc6e/research/optional-durability/REGRESSION_LIMITS.md).

## 2. Exact semantic dimensions

| API/policy | Success establishes | Visibility and failure boundary |
|---|---|---|
| Native `Store` | Atomic native-memory operation | No WAL or crash-retention promise |
| `AsyncStore` Accepted | Complete FIFO admission plus atomic memory publication | May be visible before write/sync; accepted suffix can be lost |
| `wait_written()` | Complete ordered WAL prefix handed to OS | No stable-storage promise; prior visibility is unchanged |
| `wait_durable()` | Successful sync covers the fixed prefix | Durable ACK, but not sync-before-publication visibility |
| Original `DurableStore` | Sync, then memory publication, then successful return | Retains strict durable-before-visibility semantics |
| `EachBatch` | Background sync per naturally ready batch | Healthy credit accounting covers A−D |
| Explicit `OnBarrier` | Sync only on durable request/final drain | Healthy encoded credit accounting covers A−W; A−D can grow indefinitely |

Accepted/W/D are confirmation levels; EachBatch/OnBarrier are background policies. Counting them as a fixed list of interchangeable "modes" conceals these two independent dimensions. Neither queue policy bounds total RSS, kernel dirty memory, WAL disk size, or a hard time RPO. Async has no online checkpoint. On background failure the implementation poisons later admission and ordinary Async reads; already published state is not rolled back, and already confirmed W/D is not revoked.

## 3. Necessary relationships versus current mechanisms

The stable native version used for recovery must be owned or encoded before releasing protection; a borrowed `&V` cannot outlive a native mutation/delete/table move. Generic non-Clone `V` rules out naively moving encoding into the background. The shortest current sufficient implementation encodes under existing shard protection, moves the owned bytes into a queue, then publishes native changes.

For dependent A→B, the current ordering is admission(A) before release(A), then observation(B), then admission(B). One FIFO log makes every recoverable prefix predecessor-closed. FIFO, one worker and a total ticket order are sufficient implementations, not logical lower bounds. Removing them requires a replacement for dependency closure, especially declared Keep/read keys, and an exact confirmation boundary.

Counterexample to directly attaching S4 lanes: lane X publishes A before A is durable; transaction B observes A, changes an unrelated key and is durably acknowledged in lane Y; a crash loses X's A but preserves Y's B. Full CRC frames in both lanes do not solve the missing predecessor. S4's durable-before-publication premise prevented this schedule; A2 does not. A2+S4 therefore needs a new proof, not a mechanical merge.

Likewise, holding native locks over arbitrary callbacks/serialization is not purely incidental: unlocking and later publishing the stale conditional result changes isolation and precise TTL observations. Revalidation/retry is not free and arbitrary FnOnce callbacks cannot be silently rerun.

Source: [FIRST_PRINCIPLES.zh_CN.md](https://github.com/nazozero/nazo-state/blob/05972e0732ecd1a3b36aff8f5637c753fd45bc6e/research/optional-durability/FIRST_PRINCIPLES.zh_CN.md), [`async_store.rs`](https://github.com/nazozero/nazo-state/blob/5729c1784b0f0784243f1eed4b6b7be11565305c/src/async_store.rs), [`async_commit.rs`](https://github.com/nazozero/nazo-state/blob/5729c1784b0f0784243f1eed4b6b7be11565305c/src/async_commit.rs).

## 4. Concrete remaining work and candidate reductions

### First candidate: lazy clocks for persistence encoding

`AsyncStore::change` unconditionally calls `SystemTime::now()` and `Instant::now()` before `encode_operation` (`async_store.rs:355–360`); transactions do the same (`289–298`). `DurableStore` has the same eager calls (`durable.rs:193–194`, `273–275`). For Delete and Put without TTL, `encode_operation` uses neither clock (`durable.rs:347–367`). These are identifiable unnecessary calls, including in uncontended operations.

A narrow change can lazily obtain one `(SystemTime, Instant)` pair only for the first TTL-bearing Put and reuse it throughout the transaction. All-Keep stays unlogged. No TTL means zero encoding-clock reads. Keep the wall/monotonic pairing and transaction-wide snapshot coherent, and keep errors before admission/publication. This changes no native Store, queue protocol, receipt, WAL format, or durability contract. Sampling still occurs inside the protected prepublication phase; exact instruction-time identity to the old sample is neither promised nor obtainable. Near-expiry/expired/overflow transaction tests must protect semantic behavior. Gain is unmeasured; do not inflate a likely small CPU reduction into an architectural breakthrough.

### Other source-visible costs; changes require a measured reason

| Cost | Location and consequence | Candidate and qualification |
|---|---|---|
| Full encoding before queue rejection | `async_store.rs:366–368`, `async_commit.rs:238–245` | Saturated rejected attempts already paid native lock/callback/encoding/allocation. Early reservations need refund, unknown-size, ordering and arbitrary-FnOnce semantics; not a free optimization. |
| Global queue mutex on every accepted operation | `async_commit.rs:238–260` | Carries admission capacity and ticket order. Replacing it with atomics/rings still needs capacity/ownership/order protocol; current results do not isolate pure mutex cost. |
| Notify on every successful append | `async_commit.rs:261–262` | Empty→nonempty notification can avoid redundant calls with the same state mutex and no new shared counter. A delayed first notifier can defer wakeup while later producers skip helping; evaluate tails. Condvar notify is not automatically a syscall. |
| Outer queue Vec discarded each batch | `mem::take` at `403`, drop at `425/459` | Recycling a drained empty metadata buffer could remove batch allocations, but doubles retained-buffer considerations and must preserve bounded metadata capacity. Do not add a pool without proving relevance. |
| Operations metadata Vec per transaction | `async_store.rs:292`, `durable.rs:195` | A streaming serializer could remove the intermediate Vec, but must retain exact length/error/TTL semantics. New serializer complexity is not yet justified by evidence. |
| Two progress notifications for EachBatch | `async_commit.rs:437`, `467` | W and D are distinct observable events. Removing either by default changes latency/confirmation progress. Waiter counters would add shared writes; measure before adding. |
| Async read health check | `async_store.rs:166–168`, `async_commit.rs:219–220` | One Acquire load enforces the selected fail-stop read policy. Native `Store::read` does not pay it. An unchecked memory-view API would be an explicit semantic change, not equivalent optimization. |
| Per-frame header/payload writes | `Journal::write_batch`/`write_frame` | Natural group commit groups sync, not all syscalls. Bounded writev is a separate proposal whose partial-write/error handling must preserve format and prefix proofs. |

The existing component measurements cannot be subtracted to assign a pure queue cost: direct Journal borrows one encoded payload, whereas Async clones an owned payload for every attempted admission. Historical saturation had roughly 94–99% component rejections; full API 4-caller/64B A1 had about 83%. These attempts were charged to CPU/success. Host backpressure cut wasted retries and improved some write cases, but increased complete logical-request P99.9 and hurt shared-transaction throughput; it is not a universal engine optimization.

## 5. Inherited evidence and still-open gates

A2's 60 observations compare OnBarrier versus EachBatch in one new executable. Write drained-throughput paired median ratios were 24.392/13.371/17.885/7.509 for 1×64B, 1×4096B, 4×64B, 4×4096B; drained CPU/success ratios 0.275/0.390/0.363/0.649. These remove unrequested background sync for users explicitly selecting the weaker background policy; they are not equivalently strong-durable wins over competitors.

Async 4×64B improved drained throughput by paired median 1.467 and CPU/success to 0.607, while successful-call P95/P99/qualified P99.9 worsened in all three rounds: ratios 2.326/1.911/1.778. Write's EachBatch population was insufficient for P99.9 comparisons. These negative results must accompany the throughput result.

Historical A2 correctness receipts report debug/release 100 passed, 0 failed, 5 ignored each; memory-only 42 passed; fmt and strict Clippy passed. Four A2 SIGKILL schedules recovered 9,188 witnessed ACKs, each with an additional unacknowledged transaction. All had D=0 and empty torn tails: they do not establish power-cut retention, nonzero-durable hardware guarantees, or newly exercised torn tails. No tests were rerun in this audit.

Open: native-memory end-to-end causal regression gate; strong equivalent-ACK competitor target; Async success versus complete logical-request tail/capacity target; online WAL space control; any A2+S4/P2 composition proof. Redis/Valkey TCP deployment comparisons remain separate from embedded API execution; Kevy's mmap staging and cross-shard atomicity boundaries must remain explicit.

Further primary sources: [complete report](https://github.com/nazozero/nazo-state/blob/05972e0732ecd1a3b36aff8f5637c753fd45bc6e/research/optional-durability/REPORT.zh_CN.md), [explicit sync contract](https://github.com/nazozero/nazo-state/blob/05972e0732ecd1a3b36aff8f5637c753fd45bc6e/research/optional-durability/EXPLICIT_SYNC_RESULT.md), [component audit](https://github.com/nazozero/nazo-state/blob/05972e0732ecd1a3b36aff8f5637c753fd45bc6e/research/optional-durability/COMPONENT_AUDIT.md).

## Recommendation to F

Keep `af3f425` as production. Treat A2's native-memory regression as unresolved measurement attribution rather than proof that Async added memory-path work. Use the limited controlled baseline/A2/A-A experiment before restructuring an already isolated Memory path. If a concrete patch is wanted, lazy persistence clocks are the smallest source-proven deletion, with gain to be measured. Preserve the A2 interface/durability lessons while declining an unproven fusion of global fairness, parallel strong WAL and early publication.
