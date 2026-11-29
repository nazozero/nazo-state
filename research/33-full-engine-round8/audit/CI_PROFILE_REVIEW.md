# Existing CI CPU profiles: source-bound hotspot review

## Finding and admissible use

The existing [CPU profile run 46284186946](https://github.com/nazozero/nazo-state/actions/runs/46284186946)
provides usable, independently collected **user-CPU call-stack evidence** for
ordinary borrowed reads, owned overwrites, and TTL churn. It identifies real work:

- Nazo reads spend substantial sampled CPU in hashing, table lookup and the
  borrowed-value consumer. Shared-lock admission is visible, but does not account
  for the whole read path.
- Ordinary owned overwrites execute substantial allocation and synchronous
  destruction. Nazo's caller performs those payload operations outside the shard
  guard; Kevy's public SET performs them inside it. Both remain inside the
  benchmark operation.
- Nazo TTL churn spends substantial sampled CPU reading time for two distinct
  semantic purposes: validating the removed value and creating the new deadline.
- Kevy memory-mode TTL writes construct an absolute-deadline command with no AOF
  configured. Actual samples reach its repeated lookup, clocks, formatting,
  allocation and buffer growth. Expiry-key capture and subsequent maintenance
  frees are also visible. These are concrete investigation targets before any
  general concurrency-algorithm replacement.

These profiles **do not exercise transactions**, and therefore do not measure the
round-8 retirement patch. They contain neither an F-versus-candidate A/B pair nor
the round-8 native-value/large-inline experiments. Their timings and samples stay
separate from the local 282-process campaign. This review analyzes another
execution's evidence; the reviewer also authored the retirement production patch,
so it is not an independent review of that patch.

## 1. Source, binary, environment and input identity

The workflow event is `pull_request`, with PR head
`68c0777e523d7790cf0be2b379184b6be9d8baa6`. The compiled checkout is the temporary
merge commit **`26551afca0d4469de5e26daff9cd1bd662ca62d1`**, not that head SHA.
Its immutable Git tree is `382cf7c5e9e2df6746b9b0729fe4a1c69194897f`; parents are
F `ac8f72426d1563c524b933df5c50b9980f461033` and the PR head. GitHub's commit/tree
responses, the environment receipt and all six benchmark records agree.
The benchmark reports `source_dirty: false`.

All 22 relevant local source, manifest, lockfile and workflow/script blobs were
compared against that immutable merge tree. They match, including candidate
`src/store.rs` SHA-256
`df582df8ad5d5e9d7067ce7f709736d3406cef93131e7239bc74002b01f9613b`.
The pinned Kevy `store_glue.rs` and `aof.rs` were independently fetched from
upstream commit `e756b61f68c90f889757914eed4ebe608e1ea0dd` and their Git blob hashes
match the local 7.0.0 package source used below. The complete checks are retained
in [source-binding.json](ci-profile/source-binding.json).

| Item | Recorded value |
|---|---|
| Artifact ZIP SHA-256, independently rechecked | `bc432035ac0f4b3dc002e3e4e7082e0ce32721b743fc44b674a566b3315a196b` |
| Rust | `rustc 1.100.0 (0ef1bc386 2026-11-09)`, LLVM 23.1.5 |
| Profile binary SHA-256 | `9dc45317b425fcd51ff5be9a6bf859bc89c5093ca47462fdb3fb082a04121a3f` |
| Recorded GNU build ID | `68cf219a8bc2bdcd6548c8987a7598d020cc3c5b` |
| Build | `cargo build --release --locked --manifest-path benchmarks/Cargo.toml --bin nazo-state-bench`; debug info 2 and forced frame pointers |
| Dependency surface | Kevy 7.0.0, default features disabled, `core,persist`; memory mode with manual TTL reaping and no configured AOF |
| Guest | Azure Linux `7.0.0-1020-azure`, AMD EPYC 9V74 model, 4 visible logical CPUs; topology reports 2 cores × 2 threads |
| Recording | `cpu-clock:u`, 99 Hz, frame-pointer call graphs; spawned benchmark and its own threads |
| Inputs | 2 workers, 256 shards, 65,536 keys, 64-byte payload, seed `5638887505191518548`, uniform selection, pipeline 1 |
| Duration | 1 s warmup + 5 s measured phase, one repetition; recording also includes observed preload/setup/teardown |
| Churn | 20 ms TTL, manual maintenance every 100 ms; GETDEL followed by TTL SET, explicitly nontransactional |

The model name is not evidence that the job had 80 usable physical cores. The
workflow does not pin worker affinity; scheduling on distinct physical cores is
not established. Source identity and flags are well recorded, but the artifact
does not contain the ELF itself. Its hash/build ID are receipts, not an
independently re-symbolized binary. No build or workload was run for this review.
Observed teardown does not certify completion of Kevy's detached final
reclamation before process exit. The CI wrapper does not perform the round-8
harness's explicit payload drain, and these profiles are not a complete-lifecycle
cleanup census. This does not change the synchronous replacement-Drop boundary
of ordinary public SET discussed below.
See [environment.txt](ci-profile/environment.txt),
[commands.txt](ci-profile/commands.txt), [build.txt](ci-profile/build.txt) and
[binary-notes.txt](ci-profile/binary-notes.txt).

### Collection quality

All ordinary-user attempts failed under recorded `perf_event_paranoid=4`; the
pre-existing workflow selected its enabled `sudo` attempt in all six cases.
Record, script and report exits are zero. The raw text contains respectively
1,185/1,184/1,188 Nazo read/write/churn samples and 1,187/1,179/1,083 Kevy samples;
every parsed sample has at least two stack frames, matching the status counts.
The reports state zero lost samples. This establishes usable unwinding, not
perfect visibility of every inlined or tail-called function.

All six `report.stderr` files also contain
`Invalid HEADER_EVENT_DESC: nre=1 sz=144 (min 64)`. The report's event description
is unavailable. This metadata warning is preserved rather than hidden: the
command and decoded sample labels independently identify `cpu-clock:u`, and the
decoded counts agree with the receipts. The reports show zero first/last-sample
times. Separately, the selected `perf script` fields omit timestamps. The script
field selection does not explain the independent report-header zeros; header
time metadata is uninformative here, while benchmark receipts report the
measured elapsed interval. The retained text cannot isolate the five measured seconds
from preload/warmup. [Status and warnings](ci-profile/status.json) accompany each
case's report.

## 2. What the common workload actually observes

The ordinary read uses Nazo's borrowed `Store::read` and Kevy's borrowed
`get_with`, then consumes payload length and its first/last byte. It does not
copy a value or clone a bulk Arc per read. Write allocates/copies the 64-byte
payload on both engines and synchronously handles replacement ownership. These
paths are in [backend.rs at the sampled revision][backend] (lines 51–86,
117–145, 365–393) and [kevy_reference.rs][reference] (40–68).

The six cases have zero reported errors. For these byte workloads,
`invariant_ok` is only `errors == 0`; it is not the native version/final-state
oracle of the round-8 fixed-work harness. The read checksum does consume returned
data, but repeating the same overwrite does not prove every individual write's
linearization. See [runner.rs][runner], lines 171–179 and 295–308.

There is a material **churn path-mix difference**. The payload is always 64 `x`
bytes (`main.rs:69–70`), so each returned live value contributes
`64 + 120 + 120 = 304` to the checksum. No checksum wrap is possible at these
operation counts. Therefore the existing receipts yield:

| Measured churn phase | Operations | Live GETDEL returns = checksum / 304 | Live-return fraction |
|---|---:|---:|---:|
| Nazo | 44,424,896 | 41,469,701 | 93.35% |
| Kevy | 9,620,672 | 4,466,661 | 46.43% |

These are returned-value counts, not exact expiry-reason counters; misses can
also reflect interleaving between separate GETDEL and SET calls. The same TTL
and closed-loop input policy do not produce the same live/expired path mixture
when progress rates differ. Kevy's greater expiry handling cannot all be
attributed to an intrinsically more expensive deletion instruction. The profile
does prove that its expiry paths consumed CPU in this actual run.
[Original receipts](ci-profile/kevy-churn/benchmark.jsonl) and the checked formula
are retained in [derived-summary.json](ci-profile/derived-summary.json).

## 3. CPU attribution by complete operation

`perf report --no-children` top rows are **exclusive sample-period shares**.
Indented call-graph percentages identify nested/inlined portions of those rows;
an ancestor and descendant must not be added. A function may be inlined into a
runner symbol, so a large `__rust_begin_short_backtrace` row is not necessarily
thread-startup or harness overhead. Counts derived from `perf script --no-inline`
below are explicitly labeled raw counts; inclusive stack incidence overlaps
other categories and is not an exclusive partition.

### 3.1 Ordinary reads: lookup, consumption and hashing remain first-order work

Nazo's public read specialization is 71.90% exclusive (852 samples). Its inline
tree identifies table lookup at 29.96% of the whole profile, including key
comparison at 21.27%; the payload consumer at 25.91%; and read-lock acquisition at
11.65%, including the shared fast path at 9.87%. Separately emitted hash helpers
account for 12.66% (`DefaultHasher::write`) plus 7.34%
(`RandomState::hash_one`) exclusive. Their nonoverlapping top rows sum to 20.00%,
without claiming that all hashing instructions were isolated in those symbols.
[Nazo read report](ci-profile/nazo-read/report.txt)

Kevy's map `get` is 40.44% exclusive. Its 29.40% runner-symbol row includes public
`get_with`, shared-lock admission (14.49% through `lock_read`) and guard release
(5.98%). `get_shared_with` is another 24.18% exclusive, with 21.65% attributed to
the same payload consumer. Shard selection is 4.47% exclusive, including its own
hash. Those numbers establish actual lookup/consumer/admission work; they do not
support describing 29.40% as benchmark overhead or Kevy GET as an allocating
copy. [Kevy read report](ci-profile/kevy-read/report.txt)

Source confirms Nazo hashes once, routes, and passes that hash to the table
(`store.rs:244–254,151–156`); Kevy hashes for shard routing and again for its map,
using a different hash function and representation. A count of hash calls does
not predict their CPU cost. The live-value consumer is only a few source
operations, but the sampled PCs include the memory-access path and its stalls;
25.91% is not a measurement of pure arithmetic. Without a memory/PMU experiment,
neither this nor key-comparison residency establishes a cache-miss or coherence
rate. [Nazo source][store]; [pinned Kevy source comparison](KEVY_SOURCE.md#3-shard-routing-is-part-of-the-execution-path).

**Actionable implication:** account for hashing and data access before replacing
the reader synchronization algorithm. A real caller that repeatedly addresses a
stable key already has `prepare_read` as a distinct API option. The ordinary
uniform-lookup result is not a reason to weaken the default hash's trust model or
silently substitute that API in the common benchmark.

### 3.2 Owned overwrites: visible allocation/destruction and different guard placement

Nazo write's `mutate` specialization is 47.55% exclusive. The inline tree assigns
26.77% to finding the existing bucket, 13.94% to write-lock acquisition, 2.11% to
the `Vec` handle replacement and 0.93% to unlocking. The separately emitted
`cfree` and `malloc` rows are 18.50% and 4.48% (219 and 53 samples). Their 22.98%
reported sum is real allocation/free CPU, not eliminated by moving destruction
out of the critical section. [Nazo write report](ci-profile/nazo-write/report.txt)

The source places `payload.to_vec()` before `Store::insert`; `mutate` releases
the table guard before returning the old live value, which the adapter then
drops. The entire action remains inside `Worker::apply` and its sampled operation
boundary (`backend.rs:69–79,127`; `store.rs:335–385`). Call stacks sometimes place
the free directly under the runner because of inlining; the source resolves the
guard boundary. [Sampled backend][backend]; [sampled store][store].

Kevy write's `set_value` is 45.55% exclusive, public SET 13.91%, and `cfree` 15.95%
(188 samples). The free's ancestry includes public SET. Its source acquires the
guard before `value.to_vec()`, adopts the owned payload for this representation,
and synchronously drops a displaced value without an embedded bio-drop sender.
That work occurs before the public guard is released. The `write_contended` leaf
also has 12 samples (1.02%); this establishes some slow-path execution, not total
waiting time. [Kevy write report](ci-profile/kevy-write/report.txt);
[ownership and Drop source review](KEVY_SOURCE.md#2-public-writes-and-native-destruction).

**Actionable implication:** guard placement is a real mechanism by which
allocation/destruction can affect another thread's latency. The existing
lock-external Drop fixes preserve completion semantics and address that mechanism.
These samples do not provide a gain estimate for the transaction retirement
patch, and a larger allocation percentage in one engine does not mean a larger
allocation cost per operation: each profile has its own CPU denominator.

### 3.3 Nazo churn: distinguish necessary clocks from benchmark timing

`remove` is 32.74% exclusive; its inline tree identifies table lookup (19.28%),
write admission (8.50%), removal (2.69%) and unlock (1.01%). Separate hash helper
rows total 14.81%. [Nazo churn report](ci-profile/nazo-churn/report.txt)

Parsing all original stacks, including leaves below the report's 0.5% display
cutoff, gives **295/1,188 = 24.83% raw clock-leaf samples**. This category includes
vDSO leaves with clock callers, `clock_gettime`, and `Timespec::now`; it excludes
time arithmetic and most calling code. The nearest non-inline caller partitions
them into:

| Clock role | Raw leaf samples | Source interpretation |
|---|---:|---|
| Byte-job creation of next TTL | 149 | `Instant::now() + job.ttl`, `backend.rs:130–134` |
| Validation of removed TTL-bearing entry | 135 | `remove` → `Record::live`, `store.rs:323,77–79` |
| Runner timing | 10 | End checks and sampled operation timing |
| Top-level `execute` ancestry | 1 | Top-level execution path; no particular clock call site established |

The one top-level `execute` stack does not localize the sample to preload.
`execute` also reads wall time when creating a run directory; the retained
ancestry does not select a particular clock call site. This is a wording
clarification only; the original counts and sample denominator are unchanged.

Thus most observed clock CPU is not histogram instrumentation. A freshly created
deadline and a fresh liveness decision serve different semantics. Combining the
two public calls into one operation would also change the observable intervening
state. Clock caching or fusion needs a separately justified contract; the profile
alone does not authorize it. The transaction's unconditional `Instant::now()` is
a different source candidate that these point-operation samples never execute.
The exact counters and representative stacks are in
[derived-summary.json](ci-profile/derived-summary.json) and
[selected-stacks.txt](ci-profile/selected-stacks.txt).

### 3.4 Kevy churn: canonical deadline construction is observed, avoidable work in this configuration

The principal exclusive rows include `find_by_borrow` 12.47%, `cfree` 7.29%, map
`insert` 5.91%, `set_value` 5.63%, public `getdel` 3.88%, shard selection 3.69%,
`take_entry_keepalive` 3.05% and `deadline_frame` 2.68%. The additional raw-stack
test finds **279/1,083 = 25.76% of samples contain `deadline_frame` anywhere in
their stack**, including its descendants. This is an inclusive incidence, not a
replacement for the 2.68% exclusive row and not a 25.76% predicted speedup.
[Kevy churn report](ci-profile/kevy-churn/report.txt);
[derived stack counts](ci-profile/derived-summary.json).

The sampled path is specific:

1. Public `set_with_ttl` owns the shard guard, copies the payload, formats the
   relative TTL, and calls `commit_deadline` after the SET commit
   (`embedded/ops_bonus.rs:41–48`).
2. `commit_deadline` calls `deadline_frame` unconditionally, then collects another
   `Vec<&[u8]>` for `commit_write` (`embedded/store_glue.rs:118–123`).
3. `deadline_frame` reads the stored absolute deadline, builds an `Argv`, copies
   the command/key and formats the Unix-millisecond deadline
   (`verbs/aof.rs:51–59`). The lookup also reads monotonic and wall time
   (`store/keyspace.rs:258–264`).
4. Only later does `log_argv` see `inner.aof == None` and skip appending. No AOF
   was configured by `Kevy::memory` in this run (`store_glue.rs:48–52`;
   `benchmarks/src/kevy_reference.rs:16–23`).

Actual descendants include 20 `realloc` leaf samples through `deadline_frame`
(the report shows 1.85% of the whole profile), 12 reserve-helper leaf samples,
10 grow-helper samples, and repeated lookup/clock samples. In total, 97 raw
stacks include `deadline_unix_ms`; those are a **subset** of the 279, not an
additional independent category. This ties wasted frame preparation to measured
CPU instead of inferring its cost solely from source calls.
[Pinned glue source][kevy-glue]; [pinned frame source][kevy-aof].

The sampled configuration has no consumer for this canonical deadline frame.
Creating it lazily when a recording consumer needs it is a concrete upstream
opportunity. The existing `records_writes` helper at `store_glue.rs:58–72` is
relevant, but a general patch must retain index/notification/blocker/eviction and
demotion side effects of `commit_write` across all enabled features. The current
unmodified upstream binary remains the comparison control; this review implements
no Kevy patch and claims no measured gain for such a change.

### 3.5 Expiry capture and allocator coordination are different from shard locking

Kevy always copies expired keys into `expired_keys`
(`store/notify.rs:136–145`). In this no-consumer benchmark the maintenance adapter
drains and drops those keys after `tick` (`kevy_reference.rs:98–105`). Samples
show real allocation/free coordination: 28 raw leaves are
`__lll_lock_wait_private` or `__lll_lock_wake_private`; 16 of them have maintenance
ancestry. The report further resolves an 11-sample wake branch (1.02%) through
`for_each_shard` → `take_expired_keys`' returned vector destruction → deallocation.
Some worker-side libc lock samples instead descend from deadline-frame work.
Calling all these samples shard-RwLock contention would misidentify the mechanism.
[Kevy churn report](ci-profile/kevy-churn/report.txt);
[retained example stacks](ci-profile/selected-stacks.txt).

There are 79 raw samples with maintenance ancestry in Kevy churn, versus four in
Nazo churn. These are profile fractions for different observed live/expired mixes,
not comparable per-operation maintenance costs. Lazy-expiry destruction also
occurs in workers: 40 Kevy `cfree` leaf samples have `live_entry` ancestry. A future
controlled investigation should separate expiry-state mix from notification
capture and allocator handoff. Retaining exact expiry semantics and synchronous
ownership completion matters more than swapping in a new global synchronization
scheme.

## 4. Boundaries for conclusions and the next minimal experiment

This evidence supports **where sampled on-CPU work resides** and source-backed
mechanisms for removing work. It does not measure cache-line ownership transfers,
LLC misses, memory-bandwidth traffic, kernel futex time, off-CPU queueing, scheduler
delay, or a P99/P99.9 causal decomposition. `cpu-clock:u` excludes kernel execution;
blocked threads do not accumulate these samples. Around one thousand samples per
case suffice for broad hotspots, not fine-grained percentages or causal tail
estimates. Each case has one profile run, no randomized A/B repetitions, and
preload/warmup remain in the sample denominator.

The useful follow-up boundaries are narrow:

- For Nazo retirement, use the already frozen complete-transaction campaign and
  native ownership validation. These CI point profiles cannot substitute for it.
- For default ordinary reads, preserve the public API and collision-resistance
  contract while measuring actual hashing/lookup/consumer work. The data does not
  justify replacing the lock wholesale.
- For TTL churn, first expose the returned-live fraction and hold the lifecycle
  regime comparable when investigating a specific intervention. A long-live TTL
  control or an explicitly matched offered-rate design would answer a different,
  clearly named question; no new campaign was launched here.
- For Kevy, canonical-frame preparation and unconditional no-consumer expiry-key
  capture are measured targets with identifiable outputs and feature-dependent
  obligations. Validate each removal independently through the public path before
  changing any concurrency design.

All copied evidence is in [ci-profile/README.md](ci-profile/README.md). The review
preserves raw benchmark receipts for provenance without promoting their throughput
or latency values into the local round-8 comparison tables.

[store]: https://github.com/nazozero/nazo-state/blob/26551afca0d4469de5e26daff9cd1bd662ca62d1/src/store.rs
[backend]: https://github.com/nazozero/nazo-state/blob/26551afca0d4469de5e26daff9cd1bd662ca62d1/benchmarks/src/backend.rs
[runner]: https://github.com/nazozero/nazo-state/blob/26551afca0d4469de5e26daff9cd1bd662ca62d1/benchmarks/src/runner.rs
[reference]: https://github.com/nazozero/nazo-state/blob/26551afca0d4469de5e26daff9cd1bd662ca62d1/benchmarks/src/kevy_reference.rs
[kevy-glue]: https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_glue.rs
[kevy-aof]: https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-verbs/src/aof.rs
