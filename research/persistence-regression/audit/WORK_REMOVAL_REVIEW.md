# Independent review of allocation requests and WAL submissions

Reviewed on 2026-11-30. Frozen production and measured benchmark inputs:
`835a35653b9030727714eb058f1da8a579257e26` (FrozenSource).
Supplementary probe/workflow revision: `2f34ae14e57cdabd6905a75f909dd6c3336fb8c0`.
Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
Prior: `fea801e0e62a8936300f9520768d37836c7986ab`.

This review read the frozen implementation, allocation probe, syscall collector,
six allocation JSON files, six archived phase traces, their summaries and the
successful syscall workflow's metadata/log. It independently recomputed counts
and hashes. It did not compile, run a workload, change production, or rerun a
timing experiment.

**Verdict:** the stored evidence supports fewer serializer-buffer growth
requests and simpler WAL submission structures for the candidate. It does not
support a universal reduction in allocated/requested bytes: the 64 B cases have
larger request totals and larger summed deallocation layouts. The archived WAL
counts are internally consistent and describe the traced invocations, with the
same successful synchronous commit requirement. Neither diagnostic establishes
latency or throughput improvement, physical copy volume, device barrier counts,
or a complete causal explanation of the historical regressions.
The formal campaign's recorded ext4 mount options also prohibit treating its
success/recovery observations as physical power-loss validation; see section 4.

One numerical correction matters: the archived four-worker candidate has
**240 `fdatasync` calls, not 241**. Prior has 233 and baseline has 243. The CI log,
summary and independent trace parsing agree on these numbers.

## 1. Source and artifact identity

### Allocation observation

The input is [`local-allocation/summary.json`](../evidence/local-allocation/summary.json)
and its six referenced detail files. Independent checks found:

- All six detail-file SHA-256 values match the summary.
- All 768 individual replacement observations match their respective first
  observation. Each case has exactly 128 replacements of 128 prefilled keys.
  Every aggregate counter and requested-byte total recomputes exactly.
- The six separate tx2 observations each contain one complete two-key
  transaction; their counters and requested-byte sums match the summary.
- All 25 recorded input-source blobs match their historical Git revisions or
  FrozenSource, resolving the candidate receipt's `working-tree` label by
  content rather than by that label alone.
- All 35 generated source/manifest files match the receipt, and the saved
  source receipt equals the current generated `sources.json`.
- The generator, instrumentation script and diagnostic source hashes match
  FrozenSource. All four recorded allocation-probe files match both the working
  tree and supplementary revision `2f34ae14`.
- The local allocation executable's actual SHA-256 matches the value in all six
  observations:
  `056690d151a05f55f7ee4fe8a69e3c21b9cf6110a62bc14ed999bb1d753f1070`.

The probe binary requires the `allocation-counts` feature, and its manifest
enables `persistence` for the three generated dependencies. It does not enable
`fixed-hash` or the internal timing `diagnostic` feature. The stored observations
identify production `RandomState`; the six recorded tx2 shard pairs are all
distinct-shard pairs. These are complete calls on the initiating thread, not
concurrent allocator observations or a fixed-shard performance comparison.
The mount receipt identifies ext4; the probe's `0xef53` test alone identifies
only the ext filesystem family.

### WAL syscall observation

The input is [`formal/syscalls/summary.json`](../evidence/formal/syscalls/summary.json)
and its six `.phase.txt.gz` files. The successful
[supplementary workflow](https://github.com/nazozero/nazo-state/actions/runs/46329831353)
checked out `2f34ae14e57cdabd6905a75f909dd6c3336fb8c0`. Its job metadata and log
confirm successful execution of the FrozenSource difference gate over:

```text
src
Cargo.toml
Cargo.lock
rust-toolchain.toml
research/persistence-regression/bench
research/persistence-regression/generate_variants.py
research/persistence-regression/instrument.py
research/persistence-regression/diagnostic.rs
```

The same local gate has no difference. The log then runs the unchanged
generator/instrumenter and an ordinary `cargo build --release --locked`, with
no diagnostic or fixed-hash feature argument. This is a separate CI build of
the frozen ordinary benchmark. Its common recorded ELF hash is
`9286c11d11f6facae6d41a88f52b0efb30b96a04369490fd8d79816a0429911a`;
it must not be described as the allocation executable or assumed to be the
exact binary used in the earlier timing campaign.

The downloaded archive is 62,814 bytes. Its independently computed SHA-256,
`ba8ffc5502ce40d23af6508f420500e0aa749812d86d7177e0898c61b2fe5f1c`,
matches GitHub artifact `15337273372` / `regression-syscalls-46329831353`.
All seven extracted members match the checked local evidence byte for byte.
The successful job log independently lists the same six syscall totals.

The syscall artifact contains the phase slices and hashes of the complete raw
traces, but not the complete raw trace bytes or the CI ELF itself. Therefore
the phase bytes and archive identity can be rechecked here; the complete-trace
hashes and CI ELF hash are recorded provenance, not independently rehashed
objects. The source-to-build link is the successful logged gate/build sequence.

[`local-syscalls/failure.json`](../evidence/local-syscalls/failure.json) records a
separate local `PTRACE_TRACEME` permission failure. It contains no completed
syscall observation and contributes no counts to this review.

## 2. What the allocation probe measures

[`allocation-probe/src/main.rs`](../allocation-probe/src/main.rs) delegates
unchanged pointer/layout/size arguments to `std::alloc::System`. Its counters
are const-initialized, destructor-free thread-local `Cell` values. A scope guard
turns counting off after each call, including during unwinding. There is no
probe-added persistence thread or shared counter lock.

The replacement scope includes the caller's `value.to_vec()`, the complete
public synchronous insert, serialization, journal submission, publication and
destruction of the returned old value. Input preparation, prefill, result-vector
allocation, verification, reopening, aggregation and output are outside the
scope. The tx2 scope includes both callback `to_vec()` calls and internal
retirement destruction. All six files record full payload and cardinality
verification before/after tx2 and after reopen; no performance timing is
reported.

`alloc_requested_bytes` includes both `alloc` and `alloc_zeroed` request sizes.
`realloc_requested_bytes` sums requested **new** sizes, while
`realloc_old_layout_bytes` sums the supplied old layouts. `dealloc_layout_bytes`
sums layouts passed to `dealloc`. These are Rust global-allocator boundary
requests. They are not libc-internal allocations, RSS, peak/live/retained bytes,
physical bytes copied, or device traffic. A realloc may retain its address;
these records do not track pointer movement. Summing successive new sizes can
count the same logical buffer repeatedly.

### Replacement insert: exact per-call counts

Baseline and prior have identical counts at both payload sizes. Combining them
in the following table does not discard a measured difference.

| Payload | Version | Alloc calls / requested B | Realloc calls / old layouts B / requested B | Dealloc calls / layouts B | Alloc + realloc requested B |
|---|---|---:|---:|---:|---:|
| 64 B | Baseline and prior | 3 / 168 | 4 / 120 / 240 | 3 / 288 | 408 |
| 64 B | Candidate | 3 / 180 | 3 / 140 / 280 | 3 / 320 | 460 |
| 4096 B | Baseline and prior | 3 / 4200 | 10 / 8184 / 16368 | 3 / 12384 | 20568 |
| 4096 B | Candidate | 3 / 4212 | 8 / 5100 / 10200 | 3 / 9312 | 14412 |

The candidate has one fewer realloc request for the 64 B replacement, but
**52 more requested bytes (408 to 460)** and **32 more deallocation-layout
bytes (288 to 320)**. The number of alloc and dealloc calls is unchanged. This
is adverse evidence against claiming that the prefix uniformly reduces memory
requests or buffer capacities.

At 4096 B the candidate has two fewer realloc requests, 6,156 fewer requested
bytes per replacement (20,568 to 14,412), and 3,072 fewer deallocation-layout
bytes (12,384 to 9,312). These precise request reductions are observed; the
corresponding physical movement and CPU costs are not observed by this probe.

### One two-key transaction: separate observation

Each row below is one transaction from a separate invocation, not 128 repeated
tx2 samples. Both logical writes occur in the existing atomic transaction API.

| Payload | Version | Alloc calls / requested B | Realloc calls / old layouts B / requested B | Dealloc calls / layouts B | Alloc + realloc requested B |
|---|---|---:|---:|---:|---:|
| 64 B | Baseline and prior | 8 / 504 | 5 / 248 / 496 | 8 / 752 | 1000 |
| 64 B | Candidate | 8 / 516 | 4 / 300 / 600 | 8 / 816 | 1116 |
| 4096 B | Baseline and prior | 8 / 8568 | 11 / 16376 / 32752 | 8 / 24944 | 41320 |
| 4096 B | Candidate | 8 / 8580 | 9 / 10220 / 20440 | 8 / 18800 | 29020 |

The small tx2 also moves in the adverse direction for request totals:
1,000 to 1,116 bytes, with deallocation-layout totals 752 to 816 bytes.
The 4096 B tx2 total falls from 41,320 to 29,020 requested bytes.

### Source-consistent explanation, with its limit

The prefix introduces 20 initial bytes into the same `AllocVec` before one
serialization pass. The measured request aggregates are consistent with a
different geometric capacity sequence: the small serialized buffer can finish
at capacity 160 instead of 128, while the 4096 B buffer can finish at 5120
instead of 8192. Together with the unchanged caller value and queue vector,
those capacities explain the observed layout totals. This decomposition is
a source-consistent inference; the probe does not label allocations by object
or retain an address/call-stack trace.

In particular, the baseline and prior having the same allocator request
counts is evidence against attributing the earlier prior-vs-baseline
regression to **additional allocator requests** on these complete replacement
calls. It does not rule out timing changes in existing allocations, different
concurrent queue behavior, or other unmeasured work.

## 3. Independent parsing of the archived WAL phases

All six invocations use 256 prefilled keys/shards, 128 warmup operations and
512 measured replacement writes. The one-worker payload is 64 B; the
four-worker payload is 4096 B. The collector follows all threads with
`strace -f -yy` and traces `write`, `writev`, `fdatasync`, and `fsync`.

The independent parser matched the **first syscall argument's decoded file
descriptor and entire path**, rather than accepting `state.wal` anywhere in
the text. Every WAL call is on descriptor 5 and on the expected unique path:

```text
/home/runner/work/_temp/syscall-data/nazo-persistence-{engine}-{main_pid}/state.wal
```

The strict match set equals the collector's broader match set in every
archived phase. All six non-WAL lines per phase are writes to stderr's pipe
used by the markers. Thus no payload-text match, unrelated descriptor, or
additional file contributes a count in these artifacts.

For every WAL entry, the independent review checked its completed return:
each write's requested count equals its positive returned byte count; each
writev's complete iovec list matches its declared vector count, and summed
`iov_len` equals its returned byte count; every `fdatasync` returns zero.
There are **zero failed, short, unfinished, or resumed WAL calls**, and no
`unfinished`/`resumed` line anywhere in these six phase files. There is
therefore no duplicated entry/resumption or missing resumption in this data.

| Workers / payload | Version | `write` | `writev` | `fdatasync` | `fsync` | WAL bytes returned |
|---|---|---:|---:|---:|---:|---:|
| 1 / 64 B | Baseline | 1024 | 0 | 512 | 0 | 53248 |
| 1 / 64 B | Prior | 0 | 512 | 512 | 0 | 53248 |
| 1 / 64 B | Candidate | 512 | 0 | 512 | 0 | 53248 |
| 4 / 4096 B | Baseline | 1024 | 0 | 243 | 0 | 2118144 |
| 4 / 4096 B | Prior | 0 | 233 | 233 | 0 | 2118144 |
| 4 / 4096 B | Candidate | 35 | 205 | 240 | 0 | 2118144 |

Small frames are exactly 20 + 84 = 104 bytes and large frames are
20 + 4117 = 4137 bytes. Every phase submits exactly 512 complete frames:
512 × 104 = 53,248 bytes or 512 × 4137 = 2,118,144 bytes. Baseline uses a
20-byte header write and a payload write for each frame. Prior's vectors
alternate header/payload. Candidate's vectors contain complete 4137-byte
frames, with a scalar write for each single-frame cohort.

The complete bytes between successive successful syncs also yield these
cohort-size distributions, with no pending bytes after the final sync:

| Four-worker version | One-frame syncs | Two-frame syncs | Three-frame syncs | Four-frame syncs | Total syncs | Total frames |
|---|---:|---:|---:|---:|---:|---:|
| Baseline | 57 | 110 | 69 | 7 | 243 | 512 |
| Prior | 49 | 100 | 73 | 11 | 233 | 512 |
| Candidate | 35 | 142 | 59 | 4 | 240 | 512 |

The single-worker cases all have exactly 512 one-frame syncs. Four-worker
counts differ because the ready queue forms different cohorts in these traced
invocations. These are not normal-matrix sync frequencies, and strace-induced
scheduling changes preclude using their difference as a throughput attribution.

### Phase boundaries and collector limitations

The frozen benchmark emits `measurement_start` before calling `phase()`.
Its workers cannot start the measured calls until they have been created and
passed their start barrier. `phase()` joins every worker before returning;
only then is `measurement_end` emitted. Warmup is completed before the start
marker, and verification/recovery/checkpoint occur after the end marker.

The formatted stderr marker itself is split across several writes. The saved
slice begins at the write containing `measurement_start`, after that marker's
`NAZO_PHASE ` prefix, and ends at the write containing `measurement_end`,
before its remaining PID suffix. This truncates only marker text: the actual
WAL interval is entirely enclosed. Each archived slice begins with four
marker writes and ends with two marker writes, with all WAL calls between.

The collector is adequate for these independently checked artifacts but is
not a general strace parser. Its broad regular expression could accept a path
string in another argument; it does not reconstruct unfinished/resumed calls
or require successful returns. Those are latent collector limitations, not
observed errors in this dataset. For a future collection the smallest useful
hardening is an anchored decoded-FD/path match plus explicit completion/return
checks; a collector can reject split calls unless it implements per-thread
resumption normalization. No production submission strategy is needed.

The archive preserves only the four selected syscall types and truncates
printed buffer contents to 128 bytes. It establishes submission count/length,
not an all-syscall census, a byte-for-byte full payload replay, scheduler
traces, sync durations, or physical storage barrier counts.

## 4. Durability boundary imposed by the recorded environment

The `findmnt` receipts in all four formal manifests record:

```text
journal_async_commit,nobarrier,commit=30,data=writeback
```

| Formal evidence | Recorded ext4 source |
|---|---|
| [`regression-main/manifest.json`](../evidence/formal/regression-main/manifest.json) | `/dev/mapper/cow-root` |
| [`regression-ablation/manifest.json`](../evidence/formal/regression-ablation/manifest.json) | `/dev/sda1` |
| [`regression-diagnostic/manifest.json`](../evidence/formal/regression-diagnostic/manifest.json) | `/dev/sda1` |
| [`regression-lifecycle/manifest.json`](../evidence/formal/regression-lifecycle/manifest.json) | `/dev/mapper/cow-root` |

The [kernel's ext4 mount-option documentation](https://docs.kernel.org/admin-guide/ext4.html#options)
describes `nobarrier` as disabling journal write barriers, whose purpose includes
ordering journal commits with volatile write caches. `data=writeback` does not
preserve the data-before-metadata ordering of `data=ordered`.
`journal_async_commit` permits the commit block to be submitted without waiting
for descriptor blocks. `commit=30` concerns the maximum age of a running
filesystem transaction; it must not be read as evidence that each explicit
`fdatasync` waits or is deferred for exactly 30 seconds.

The reviewed Nazo source still calls `sync_data` before declaring a cohort
complete and before publishing its operations. These traces show successful
returns from the expected sync calls. Injected write/sync failures, fail-stop
behavior, process termination and reopening check the application state
machine and recovery logic. They do **not** cut power to the block device,
validate volatile-cache protection, exercise loss of the host kernel's cache,
or independently certify the underlying virtual storage stack.

Consequently, the supported statement is: **the candidate preserves Nazo's
application-level atomic commit and synchronous-API contract, under the same
filesystem/device assumptions as its prior implementation**. Equivalent
physical power-loss guarantees across engines have not been experimentally
established by this campaign. A shared mount and successful sync returns are
insufficient to upgrade that statement, particularly with these recorded
options and without storage cache/protection evidence. This is an environment
and evidence limit, not a newly identified prefix-frame semantic defect.

The supplemental syscall archive does not include its own `findmnt` receipt;
this review does not infer its exact mount options from another CI job. The
local allocation receipt has its own mount description. Neither observation
provides physical power-loss testing.

## 5. Claims justified by these observations

| Claim | Review |
|---|---|
| Candidate has fewer allocator calls overall | Qualify: alloc/dealloc call counts are unchanged; realloc requests fall by one for small and two for large replacements. |
| Candidate requests fewer bytes | True for these 4096 B cases; false for the 64 B replacement and tx2 cases. |
| Candidate copies fewer physical bytes | Not measured. No address/movement, allocator-internal or memory-bandwidth evidence is present. |
| Candidate performs fewer WAL syscalls than prior on one-worker writes | False as a count claim: one `write` replaces one `writev`, and both retain one `fdatasync` per call. |
| Candidate reduces iovec work relative to prior | Source and traces agree: a single-frame cohort avoids writev; multi-frame cohorts use one iovec per frame instead of two. Timing benefit requires separate evidence. |
| Candidate eliminates CRC or serializes fewer times than prior | False. Both serialize once and CRC the payload once. Candidate moves CRC/header preparation before queue admission; CRC remains a separate payload scan. |
| Candidate removes queue allocation or commit coordination | False. The `Vec` queue lifecycle, ticket checks, mutex/condvar leadership and completion protocol remain. |
| Candidate writes less WAL data | False for these loads: each version submits the same 512 frame sizes and total bytes. |
| Candidate weakens sync frequency to win | The source retains sync-before-success for each cohort and publication after completion. Counts are schedule-dependent; the traced candidate actually has more sync calls than prior in its four-worker observation. |
| The campaign proves equivalent physical power-loss durability | No. Its formal mount receipts include `nobarrier` and `data=writeback`; no storage power interruption or cache/protection validation is present. The supported equivalence is the application-level contract and reviewed state machine under the same storage assumptions. |
| These diagnostics prove the historical tail/throughput root cause | No. They verify work shape and eliminate several incorrect explanations; the time spent in kernel iovec import, allocator movement, runnable delay, storage blocking and handoff is not separately measured. |

The unchanged atomic-frame, sync-before-publication, fail-stop and recovery
properties are reviewed in
[`FINAL_SEMANTIC_REVIEW.md`](FINAL_SEMANTIC_REVIEW.md). Allocation counting and
ordinary successful syscall traces supplement that review; they do not replace
the fault controls or make new crash-guarantee claims.

These results support keeping the implementation small. They provide no
evidence for a new buffering pool, queue policy, delayed flush, special payload
codec, extra serialization pass or adaptive batching mechanism. Any remaining
causal question should first be addressed by the narrow observational checks
identified in the semantic review, on the specific failing load and host,
without expanding the production protocol.
