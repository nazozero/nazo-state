# Engine comparison: equivalence and exclusive-resource gate

Prepared **2026-11-29** for the independent number-theory/algebra study. This is a prospective protocol, not an experiment or an engine-result claim. Current C1/C2 kernels failed their advancement gate; do not build full adapters for those kernels. A new candidate must first survive its proof, adversarial tests and strong component controls. This preparation does not discharge the requested fair formal experiments.

## 1. Freeze identities before choosing a machine

The immutable engine Baseline is `306d40af3cbf2fa591ddc7735064078ce2000903`. Authorized first-round reference pins are **Kevy Embedded 7.0.0**, published-crate VCS `e756b61f68c90f889757914eed4ebe608e1ea0dd`, and **Valkey 9.2.1**, `d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef`. Kevy's linked source tag is separately `c9ab549dad6970f1ab4816b97e5ef306cb5aef16`; preserve crate checksums and the recorded source correspondence, rather than substituting a tag for the package actually built. These are historical controls, **not assertions about the latest releases**.[B2]

Immediately before a future freeze, check upstream release/package records, choose and pin any additional current controls, and save retrieval dates, source archives, SHA-256, dependency locks and edition/compatibility patches. Never pool different versions' rows. Build candidate, Baseline and Rust comparison code with **exact Rust 1.100.0 / Edition 2024**, not the first round's 1.100.1. Verify Kevy's actual manifest editions; any necessary Edition 2024 adaptation must be a disclosed minimal compatibility patch, independently reviewed and retested. Record transitive dependency editions separately. If an adaptation cannot preserve the selected contract, that row is ineligible.

Valkey remains a C program: record its actual C compiler, linker, flags, allocator and dependency versions. Describe its client harness as Rust 1.100.0; never claim that the Valkey server itself was built by Rust.

## 2. Contracts that can honestly be compared

**There is no unchanged all-three contract equivalent to Nazo-State's complete native API.** Arbitrary non-serializable, non-Clone `V`, in-process borrowed `&V`, ownership/destructor behavior and an arbitrary once-executed Rust `FnOnce` closure cannot be represented by Valkey's byte protocol. A client-side WATCH/retry loop does not preserve a callback with external side effects. Kevy's borrowed byte API supplies an important subset, not arbitrary native `V`.[B1,B2,V1]

| Tier | Eligible comparison and exact boundary |
|---|---|
| **Native engine** | Candidate versus fixed Baseline: borrowed native values, callback once, staged-panic behavior, declared-key isolation and the complete chosen persistence contract. Kevy may join a separately labeled borrowed-byte-read subset through `get_with`; Valkey is inapplicable. |
| **Shared byte operations** | All three may compare exact finite binary keys/values, full byte GET, SET, GETDEL and atomic SET-NX. Specify every return value, missing-key result, ownership/copy boundary and overwrite TTL policy. Start with nonexpiring memory operations. Full-byte client results require comparable ownership; do not silently substitute borrowed inspection. |
| **Restricted atomic application operation** | A prevalidated, nonoverflowing two-key transfer can compare normal successful-path isolation: Nazo declared-key transaction, correctly routed Kevy `atomic_all_shards` (or one-shard `atomic`), and an audited Valkey script. Reject malformed inputs before writes. This does not establish arbitrary panic/error rollback or cross-shard crash atomicity. |
| **Acknowledged local durability** | A qualifying byte-operation subset can compare complete mutation persistence before success. Require crash qualification per operation. Full Baseline publication-after-sync, corruption detection and poisoned-writer behavior remain additional native obligations, not consequences of an “Always” setting. |

A lazy inspection workload may request only `(length, first byte, last byte)` and use each engine's shortest semantically equivalent public path; charge all commands/scripts, copies and synchronization needed to obtain one consistent result. Keep it separate from full-byte GET. Direct embedded calls versus Valkey TCP are a **deployment comparison** with all resources charged; they cannot isolate a new table algorithm. A common transport adapter would be a separate experiment, built only after a candidate survives.

### Qualification cases, before timing

- **TTL:** Baseline observes an exclusive monotonic deadline after acquiring protection and one instant after locking all transaction keys.[B1] Valkey documents millisecond computer-clock expiry, including sensitivity to clock jumps.[V2] These are not identical contracts. Keep exact native boundary/snapshot tests separate; a common TTL tier needs an explicitly proved clock, rounding and snapshot model. Until then, only label restricted safely-live/already-expired byte traces, not equivalent boundary-TTL performance. Test delayed acquisition, expiry between transaction reads, NX on expired state, renewal racing cleanup and restart downtime; never hide incorrect expiry with timing tolerance.
- **Atomicity and failure:** Check histories against a sequential model, including ordinary reads during multi-key changes; final sum conservation alone is insufficient. Count callback invocation and force panic before publication. Baseline's guarantee excludes interior mutation/external effects and panicking Hash/Eq/destructors.[B1] First-round Kevy characterization found write visibility after closure panic and did not establish cross-shard durable all-or-nothing commit; requalify before admission.[B2] Valkey EXEC does not roll back execution-time errors.[V1] Exclude unsupported cases explicitly rather than weaken Baseline's native requirement.
- **Crash and sync:** Use fresh directories, acknowledged transaction IDs and an independent acknowledgment ledger. Interrupt at append/sync/publication/checkpoint boundaries; recovery must retain acknowledged commits and never partial qualified transactions. Separate process-kill, torn-tail, corruption, I/O-error and actual device/power-failure evidence. A process kill does not test power-loss guarantees. Use Baseline synchronous mode, Kevy `AppendFsync::Always`, Valkey AOF `appendfsync always` plus `no-appendfsync-on-rewrite no`; record effective configuration and storage guarantees.[B2,V3] If using `WAITAOF`, charge it, check returned counts, and do not place the blocking requirement inside MULTI/script, where it does not block.[V4] EverySec, RDB-only and enqueue acknowledgments are different tiers.

## 3. Work, space and workload normalization

Freeze a table of logical operations, primitive calls, successful/rejected outcomes and byte counts. One remove/insert pair is either one labeled pair or two labeled calls; one transaction is one commit plus its declared key count. Count NX rejections separately. Charge retries, parsing, allocation, result consumption, callbacks, serialization, expiry maintenance and durability barriers to the operation or a declared lifecycle phase. Preserve all failures and raw samples. Preloaded scripts/prepared handles need explicit construction costs and reuse counts.

Use identical keys, values, operation traces, initial live populations and churn histories; separately record internal load/capacity because equal load factors are not architecture-neutral. Include cold growth, steady occupancy, delete/insert rotation, TTL renewal and cleanup, shrink/reload, checkpoint/rewrite and recovery. Equal final maps do not imply equal retained space. Measure construction, current steady space and the **peak** across resizing/repair/checkpointing; report requested allocation, process-tree RSS/PSS, cgroup memory/cache, journal/disk bytes and sampling limitations distinctly.

Set equal total RAM and CPU budgets and an agreed no-eviction policy for exact storage. Include Valkey server/client, embedded workers, maintenance, AOF threads, temporary buffers and shared allocation overhead. Do not compare a server's `maxmemory` number with an embedded process's RSS cap. Report any OOM/refusal as an outcome; do not silently lower only one engine's population. Tune shard/thread/maintenance settings within the same preregistered budget on separate tuning traces, then freeze them. Keep equal-data throughput and memory-constrained capacity questions separate.

Preregister both independently paced latency and closed-loop saturation experiments, pipeline depths, warm-up, repetitions of identical seeds and distinct-layout seeds. Retain actual request latencies/sample counts, queueing, throughput, CPU time and error counts. Never relabel a batch completion as per-request tail latency or combine different winning controls into an invented lifecycle.

## 4. Exclusive-resource evidence and prospective commands

The current record has affinity to vCPU 4, nine exposed vCPUs and a cooperative lock. It lacks a verifiable exclusive host/vCPU reservation, trustworthy physical sibling allocation, useful exclusive cpuset evidence and a documented independent storage reservation. Affinity and low apparent contention cannot fill these gaps. **No qualifying machine is asserted to exist; this protocol does not authorize paid provisioning.**

Before formal execution, the operator must supply a reservation record covering the entire run: host identity, lease/job ID, UTC interval, sole tenancy or documented exclusive non-overcommitted physical cores with their SMT siblings, NUMA/RAM allocation, and storage ownership/firmware/cache/sync guarantees. Reserve the shared cache/NUMA bandwidth domains needed by memory-sensitive tests; unexplained competing use keeps those claims diagnostic. Separate housekeeping/IRQs and the load generator explicitly; include their resource budget. On virtual hardware, guest topology/cgroup files cannot certify absent host contention: require host/provider reservation evidence or keep the result diagnostic.

The following are **prospective read-only capture examples**, not commands run here. Capture Cargo metadata in each frozen Rust workspace, including the independent reference harness. Variables identify an already provisioned, approved resource and manifest-selected paths:

```sh
rustc +1.100.0 -Vv
cargo +1.100.0 -V
cargo +1.100.0 metadata --locked --offline --format-version 1
"$STUDY_CC" --version
"$STUDY_VALKEY" --version
uname -a
lscpu -J
lscpu -e=CPU,CORE,SOCKET,NODE,ONLINE
cat /proc/cmdline
cat /sys/devices/system/cpu/smt/active
cat "$STUDY_CGROUP/cpuset.cpus.effective"
cat "$STUDY_CGROUP/cpuset.mems.effective"
cat "$STUDY_CGROUP/cpuset.cpus.partition"
cat "$STUDY_CGROUP/memory.max"
ps -eLo pid,tid,psr,comm
findmnt --json --target "$STUDY_DATA"
lsblk -J -o NAME,TYPE,SIZE,FSTYPE,MOUNTPOINTS,MODEL,SERIAL
```

Also archive per-core `thread_siblings_list`, every process/thread's observed `Cpus_allowed_list`, frequency/turbo/THP settings, NUMA placement, cgroup limits/pressure/events, device write-cache policy, effective server configuration and scheduler/provider reservation output. Sample resource state before, during and after trials. A cgroup partition file is supporting evidence, not proof by itself.

The manifest must bind: contract/tier and permitted failures; candidate/Baseline/reference commits; archives/locks/patches; complete build commands, compiler outputs, features and binaries' hashes; hardware/reservation evidence; workload generator/seed/order; clock/TTL model; maintenance/sync settings; CPU/RAM/disk budgets; trial start/end and operation denominators; raw outputs, correctness results, exclusions and their reasons. Verify it immediately before execution. Prebuild outside the measured interval; serialize experiments; invalidate reservation breaks instead of silently deleting their samples.

## 5. Advancement decision

Proceed only after **(1)** a new candidate survives its component gate, **(2)** independent reviewers approve the specific contract adapters and fault histories, **(3)** versions/builds are frozen, and **(4)** exclusive-resource evidence is complete. Then publish/checkpoint the manifest before a long run, preserve raw data immediately afterward, and independently recompute comparisons. Until all four pass, retain “preparation” or “diagnostic” status. A native-only win and a restricted byte-operation win answer different questions; neither substitutes for a demonstrated complete-engine replacement.

### Evidence used

- **[B1]** Authorized Baseline [semantic contract](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/docs/semantics.md), read from the retained local source.
- **[B2]** Authorized first-round [reference source audit](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/docs/reference-engines.md) and [benchmark protocol](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/benchmarks/README.md), read locally. Kevy facts above are attributed to that pinned audit; a fresh public source fetch was unavailable in this pass, so future admission requires reinspection of the exact downloaded crate. No other contemporary round-two work was read.
- **[V1–V4]** Valkey primary documentation, retrieved 2026-11-29: [transactions](https://valkey.io/topics/transactions/), [expiry](https://valkey.io/commands/expire/), [persistence](https://valkey.io/topics/persistence/), [WAITAOF](https://valkey.io/commands/waitaof/). These live pages inform the gate; version-specific code must be pinned and inspected before qualification.
