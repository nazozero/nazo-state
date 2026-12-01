# Independent source audit and inherited evidence index

Review date: 2026-12-01. Base: `af3f425c13d345e168eddb91dec60ee53baee237`.
The final source re-read below identifies candidate
`925a0e7b12674ee8a19c16886a885c6c44a4b1a5`.

This review was performed independently of the implementation author. It did
not modify core files, run performance loads, or execute inherited scripts.
Source inspection is not a substitute for the coordinating runner's tests.

## Reviewed snapshot

The source and delta review read the following file bytes. Later edits require a
focused delta review; these hashes are not claimed to identify the final candidate.

| File | SHA-256 |
| --- | --- |
| `src/async_commit.rs` | `17aac03463d8342f3562c4162c573cc162761bc84124399e8cfc1b037a49e6c7` |
| `src/async_store.rs` | `7fcdc431cdd938eb6a6cfff477e0459b454022e43795a4524429af3c5c675dab` |
| `src/durable.rs` | `b201f5b660a54430ee4032ea0d4c97fa6b90ce7fc757de0d9dd7c9123a7649db` |
| `src/journal.rs` | `5632e84c1604b11daeb19038ad0c8a45d716baaedf8c190b1faf9352f99b6f23` |
| `src/store.rs` | `42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053` |
| `src/commit.rs` | `f2bfb453b4814b47f85c7d0e4a1f2be35b0ea432eaa49484abde9ab798a280f6` |

The native core and existing strong committer match the base source bytes in
this snapshot; the table also identifies their unchanged hashes.
`DurableStore` extracted its existing open/replay body into `recover_store`;
the existing `Journal::append_batch` body remained unchanged. New background
write/sync methods reuse the same frame encoding and strict recovery parser.

## Source reasoning

### FIFO is a dependency order

`Store::mutate` and `Store::transact` call `before_publish` while holding all
affected shard locks. Serialization and `try_append` finish before publication
and unlock. If operation B observes a value published by A, A has already
enqueued when B can acquire the conflicting lock; B therefore receives a later
ticket. The single worker appends the queue in ticket order. Disjoint operations
may be ordered before their in-memory publications finish, but do not reorder a
read-from dependency. Arbitrary external aliases and hidden mutations remain
outside the existing isolation contract.

Each transaction's mutations form one encoded payload and one length/complement/
CRC frame. Recovery decodes the whole payload before applying its operations to
an unpublished store. A torn final payload is discarded, and a fully present
checksum-invalid frame causes recovery failure rather than silent omission.
No per-shard durable decision or second recovery architecture was introduced.

### Acceptance, publication, and failure are distinct

Admission checks both the terminal failure state and the byte/record budget
under the queue mutex. Encoding/admission errors occur before the core publishes
staged mutations. The callback is `FnOnce`; the implementation does not retry it.

An important race is handled correctly: the worker may fail after `try_append`
succeeds but before the producer publishes or returns. `AsyncStore::accepted`
does **not** replace a `Some(ticket)` acceptance with a late health error. The
producer returns `Accepted`, and its receipt reports the persistence outcome.
This avoids returning an ordinary pre-publication error for a mutation that was
already admitted and may have become visible.

`wait` tests the established prefix before checking later failure. Thus a later
failure cannot revoke a previously established Write or Sync guarantee. A batch
write error may leave some complete frames on disk without advancing `written`;
the returned error is conservatively uncertain, not a claim that no bytes were
written. The journal becomes poisoned and the worker stops instead of retrying
the whole partially written batch.

Ordinary reads check health while holding their shard read lock. A read that
passes the check concurrently with later failure may return; no operation can
retroactively turn that observation into a durable observation. Use the receipt
API when that distinction matters.

### No-op observations and read receipts

The core deliberately skips `before_publish` for Keep/all-Keep. The wrapper then
captures the current accepted fence. This covers any predecessor it observed;
capturing after unlocking can add unrelated later records, but cannot remove a
predecessor. It avoids a redundant WAL frame. Failure during a no-op may return
an error from `fence`, which is truthful because no new mutation was published.

`read_with_receipt` captures its fence under the existing read lock. That receipt
covers the observation's accepted predecessors and may include unrelated work.
It is not a simultaneous cross-key memory snapshot. The receipt borrows its
actual `AsyncCommitter`, preventing cross-instance or restart ticket confusion.
Recovered records are covered by the successful open/recovery synchronization;
new per-handle ticket zero does not erase that guarantee.

### Bounded retained backlog, with an explicit boundary

Admission charges encoded `Vec::capacity() + 20` and one record. The worker takes
the queue without releasing those charges, so in-flight buffers and newly queued
buffers share one budget. It drops the completed batch before subtracting its
charge. A terminal worker failure unwinds/drops in-flight buffers before clearing
queued buffers and returning charges to zero. `accepted - durable` is retained
in status even when failed buffers have been freed.

This is **not** a total-process memory ceiling. The bounded encoder limits each
producer separately before admission. Concurrent producers on distinct shards
can collectively retain multiple such buffers; native values, transaction
descriptor arrays, allocator overhead, queue vector metadata, and caller-owned
inputs are separate. The documentation correctly identifies this accounting
boundary. Results must not label the default 16 MiB setting as a 16 MiB process
RSS cap. The record limit bounds live queue entries; vector capacity may have
allocator/geometric slack.

The request path never drains the queue or performs WAL file I/O to create room.
Full capacity returns `WouldBlock` before publication. Mutex acquisition and
serialization still consume CPU/time and must be included in latency and
CPU/success, including rejected attempts.

### Fixed fences, worker failure, and shutdown

Each worker batch captures a fixed `end = accepted`. Later submissions stay in
the new queue, so a fence is not extended by future admissions. The worker
publishes `written` after successful complete writes and `durable` only after
successful `sync_data`. It synchronizes every naturally collected batch; Write
waiters return earlier but do not select a separate no-sync I/O policy.

The worker catches unwind, records terminal failure, and wakes progress waiters.
It owns `Journal` outside the unwind boundary and passes a mutable borrow to
`run_worker`. After failure it waits for `closing` while retaining the journal,
so a failed but live store still owns the directory lock. An earlier in-progress
draft moved Journal into `run_worker`, which would have released that lock on
failure; the implementation author had already corrected this before the full
debug run. The reviewer re-read the corrected lifetime explicitly rather than
relying on the stale draft.

`Drop` sets closing, wakes the worker, drains accepted work, and joins. Receipts
borrow the owner, and `close(self)` requires exclusive ownership; safe callers
cannot concurrently admit through the consumed object. `finish` only confirms
the prefix it captures and leaves future admission open. `Drop` cannot report an
I/O error; applications requiring confirmation must call `finish`/`close`.
Shutdown has no hard time bound if the operating system blocks in I/O.

No additional publication-path panic guarantee was silently introduced. As in
`DurableStore`, Hash/Eq/destructors must not panic or re-enter, and serialization
must not mutate stored values. User callback and serialization failure occur
before admission. The existing core's post-admission table allocation behavior
is unchanged; ordinary allocation failure may abort the process rather than
return a transactional I/O error.

## Findings and required validation

No confirmed correctness blocker was found in the reviewed source snapshot.
This statement applies to source inspection under the documented preconditions;
it is not a final acceptance certificate.

| Item | Review result / required evidence |
| --- | --- |
| FIFO, conflicting dependencies, complete transaction frame | Source reasoning supports correctness; retain concurrent dependent-transaction crash oracle. |
| Backpressure with in-flight I/O | `queued_and_inflight_buffers_share_one_hard_admission_budget` passed in the coordinating debug log. |
| Write failure, old durable receipt, panic before a batch | The corresponding backend tests passed in that log. |
| **Write success followed by sync failure or panic** | Review feedback led to `failure_after_write_preserves_written_but_never_claims_durable`: real write, published written prefix, gated panic before sync, written still succeeds and durable fails. Read and passed. The separate actual sync-EIO control below also passed. |
| Fixed barrier target | `fixed_fence_does_not_wait_for_later_accepted_work` passed: a later admitted record remains outside the earlier completed fence. |
| All-Keep/noop fences | `memory_publication_and_noop_fences_progress_while_wal_is_blocked` passed, including observation, Keep, covering receipt, no added frame, and reopen. |
| Admission failure vs published state | Store-level queue-full and oversized/serialization-error tests passed with unchanged staged transaction state. Source inspection confirms no callback retry. |
| Failure immediately after admission | Source establishes that a `Some(ticket)` is never relabelled by a late health check. The store-level failure test also confirms accepted memory is not rolled back and subsequent reads/prepared reads/admissions fail. |
| Close and directory ownership | Successful close/reopen, failed-but-live exclusive ownership, and separate Drop-drain tests passed. |
| Shared format and strict baseline | Async/Durable reopen in both directions passed; native core/committer source remains unchanged. Existing strict tests are included in the coordinating debug log. |
| Performance / actual device retention | Not tested by this reviewer. SIGKILL validates process recovery and OS-cache survival, not physical power-loss durability. |

The reviewer independently inspected `validation/debug.log`, SHA-256
`5907e66934436ac6d41e8bac760ed6fa8ad0848e4e4611608fd816d9360cccce`.
It records 96 passed, zero failed, and five ignored tests across all listed test
binaries/doc tests, including all nine new backend and six store-level tests.
The log was produced by the coordinating runner, not by this reviewer's own
execution. Ignored cases are not counted as passed.

## Independent read of syscall fault evidence

The reviewer read the interposer and probe source, all four raw trace/stdout/
stderr sets, the result manifest, and the final recovered WAL bytes. No fault
case was rerun. Every manifest stdout/trace exactly matches its corresponding
raw file; all four reported return codes are zero and all four stderr files
are empty. The actual interposer source and probe ELF hashes match the manifest.

| Artifact | Verified SHA-256 |
| --- | --- |
| `faults/interpose.c` | `f0a34d00e37afb1432c880bfe9298f4faeb2deba40b88ed6f2f4cfc1d6ee10e5` |
| Executed `async_fault_probe` ELF | `730fd6fe0f60481e3d0e5db879af87d098db8d026b1d9d98dbcb373b7c461022` |
| `validation/syscalls-v1/results.json` | `494e3fb55d36b770679128c01e39f7e5b12b131d1c931b6e165e78dc9f05b72b` |

| Control | Raw evidence and observed result |
| --- | --- |
| `block-write` | The worker reaches the armed 20-byte frame-header write and emits `block_enter`. The probe waits for that gate, then verifies both transaction values, admits another record, observes a full-queue rejection without partial publication, and only then releases I/O. The trace continues with the 9-byte transaction payload, sync, and the next complete 5-byte record plus sync. |
| `write-eio` | The first armed frame-header write returns injected `EIO` (5). Both new receipt waits fail; the previously durable receipt remains valid, new reads/writes fail, and a live failed handle retains exclusive directory ownership. Recovery contains only the protected preceding record. |
| `partial-enospc` | A real write returns 10 bytes from the 20-byte header; the next attempted 10-byte remainder returns injected `ENOSPC` (28). Neither new prefix is confirmed, admission closes, and reopen repairs the incomplete final header while retaining the protected record. |
| `sync-eio` | Both complete header and payload are written, then the actual `fdatasync` call returns injected `EIO` (5). The Write receipt succeeds, the durable receipt fails, the old durable receipt remains valid, and the memory API fails closed. Recovery contains the complete new transaction under retained OS cache. |

Every armed WAL `write`/`fdatasync` trace names `nazo-state-wal`, establishing
that these exercised file calls occur on the background worker. The blocked
case separately establishes that memory publication and fail-fast admission
can finish while that worker is stopped in its WAL syscall.

An independent in-memory parser checked `NZSTATE1`, each length complement,
frame length, and CRC for every final WAL. The complete postcard payload bytes
are `[[1,0,1,11,0], [2,0,2,22,0,0,3,33,0], [1,0,4,44,0]]` in the blocked
case; only the first payload remains after write-EIO and partial-ENOSPC; the
first two remain after sync-EIO. These encode the protected key `1=11`, the
atomic pair `2=22, 3=33`, and (only for the blocked control) the next key `4=44`.

These controls support real syscall failure handling, the separation of Write
from durable confirmation, and incomplete-header recovery. They are not
physical power-loss tests or proof against every possible payload-sector tear.
The traces begin after the protected record's durable acknowledgement and do
not purport to inventory every file call during open/recovery.

The separate semantics reviewer completed the twelve process-kill cases in
[CRASH_AUDIT.md](CRASH_AUDIT.md), with machine-readable input identities and
checks in [validation/crash-audit.json](validation/crash-audit.json). This
source reviewer read that report but did not rerun or independently duplicate
its 383,787 checks. It reports three actual Async lost suffixes of 28, 193 and
42 accepted transactions, and no lost externally witnessed Write or durable
prefix. The report carefully retains unacknowledged recovered transactions,
signed kill-request timestamp differences, and the limitation that surviving
WAL files were inspected after the first normal recovery. Its v3 crash-ELF
identity is preserved separately from the performance campaign.

## Inherited public evidence packages

The JSON inputs were the current GitHub issue/comment snapshots downloaded by the
coordinator. Only each comment's Markdown `body` was decoded; duplicated
`body_html` fields were ignored. Standard Base64 was decoded with validation,
fragment numbers were required to be exactly `1..N` with no duplicates, decoded
fragments were concatenated in numeric order, and the whole-file SHA-256 was
checked against the expected hash in the public comments. Archives were opened
in memory to count members; nothing inside them was executed or extracted.

| Package | Parts | Compressed bytes | Regular files | Uncompressed regular-file bytes | Verified SHA-256 |
| --- | ---: | ---: | ---: | ---: | --- |
| `CNB64-methods.tar.gz` | 1/1 | 39,781 | 23 | 106,385 | `f4ebd03c66fdab1aecf719325b825f587c71d8a74096358b1ad4a819bbcbe6ea` |
| `CNB64-results.tar.xz` | 9/9 | 338,564 | 47 | 2,607,265 | `bdf32d1e4d9e7078f9ac3f0e7d36af37beacc761101a16dcc8b8c5bce2e3b913` |
| `issue66-methods.tar.xz` | 1/1 | 31,488 | 25 | 96,477 | `d1037102e08784a820b04a8968be5e7b2d9ba1136ffd33abf8889f351d95428a` |
| `issue66-data.tar.xz` | 3/3 | 101,288 | 36 | 341,339 | `75c5a8af16d4449d1f70b0587841adeccf52bd474f476761c8c613b49e1bf425` |

Input snapshot SHA-256:

- `inherited/issue-64.json`: `03c21d2d828b6d8a91302ed219bdab02ff803be75838a7004df51ef018277841`
- `inherited/issue-66.json`: `b854172fda87f41e1f2389e90279148e2f5353ab7aaa0895b6a653177bff1a28`

These paths identify the coordinator's task-level input directory, not a promise
that the raw JSON snapshots are committed beside this document.

### Public reconstruction sources

- [#64 methods](https://github.com/nazozero/nazo-state/issues/64#issuecomment-7275085170).
- #64 result fragments in order: [1](https://github.com/nazozero/nazo-state/issues/64#issuecomment-7288023003), [2](https://github.com/nazozero/nazo-state/issues/64#issuecomment-7288025430), [3](https://github.com/nazozero/nazo-state/issues/64#issuecomment-7288029034), [4](https://github.com/nazozero/nazo-state/issues/64#issuecomment-7288031256), [5](https://github.com/nazozero/nazo-state/issues/64#issuecomment-7288033587), [6](https://github.com/nazozero/nazo-state/issues/64#issuecomment-7288035984), [7](https://github.com/nazozero/nazo-state/issues/64#issuecomment-7288038304), [8](https://github.com/nazozero/nazo-state/issues/64#issuecomment-7288040199), [9](https://github.com/nazozero/nazo-state/issues/64#issuecomment-7288042170).
- [#66 methods](https://github.com/nazozero/nazo-state/issues/66#issuecomment-7296244431).
- #66 data fragments in order: [1](https://github.com/nazozero/nazo-state/issues/66#issuecomment-7296275475), [2](https://github.com/nazozero/nazo-state/issues/66#issuecomment-7296276020), [3](https://github.com/nazozero/nazo-state/issues/66#issuecomment-7296276598).

### Useful package contents, without rerunning prior work

`CNB64-methods` contains `REPRODUCE.md`, controlled I/O scripts, timing/expiry
diagnostics, qualification and summary programs. `CNB64-results` contains
`environment.compact.json`, `formal.csv`, `fifo.csv`, `fifo_examples.csv`,
capacity controls, audit and correctness data. These are the original receipts
to consult when defining ordinary-core and deployment controls.

`issue66-methods` contains campaign/build, I/O-control, fault/crash, identity and
analysis scripts. `issue66-data` keeps CNB/WSL environments and separate primary,
lanes, coverage, crash, faults, fullhash-transaction and stack/tail evidence.
Do not pool those different devices with this host's results, and do not reuse
an old toolchain identity as the identity of a new build. This hash review
establishes package integrity and inheritance availability, not independent
reproduction of their reported performance ratios.

## Separate A2 source review: explicit synchronization

This section reviews a later worktree and does not change the A1 source
identities, test evidence, measured observations or acceptance conclusions
above. The worktree is `nazo-state-explicit`, based on
`925a0e7b12674ee8a19c16886a885c6c44a4b1a5`, on branch
`research/optional-durability-explicit-20261201`. Its
`EXPLICIT_SYNC_PLAN.md` fixes one hypothesis: an application requiring only
successful OS write completion need not synchronize every batch. The source is
now frozen at `7d7c39bd55708e81141c93fc29c9494973ffaa5e`; the reviewer checked
its clean worktree, commit blobs, unchanged source before/after the correctness
gates, and the exact test-log hashes. The performance and external A2 crash
campaigns were still pending when this source/gate review completed. This is
not a production-adoption finding.

The reviewer independently reread the complete worker, admission, receipt
waits, barrier, finish, Drop, and AsyncStore forwarding, then checked these
SHA-256 values on disk:

| A2 path | Reviewed SHA-256 |
| --- | --- |
| `src/async_commit.rs` | `1793566218d9c5678125c51f2f3e357ed80b6bbf27dba67f503b270b8daf7f04` |
| `src/async_store.rs` | `a3493c93524f44d10f5830ae9c285891d02a65d196daed43da00e8fd91ba1460` |

Store, Committer, Journal and DurableStore retain the four exact file hashes
listed in the A1 audit. The new policy is inside the existing asynchronous
worker; the strict and memory core source has not changed.

No source-level correctness blocker was found in this snapshot. The
following details are necessary to that conclusion:

1. **The policy changes a guarantee and its corresponding cost together.**
   `AsyncSyncPolicy::EachBatch` remains the default. Its write, sync, buffer
   release and credit-return order remains the A1 order. `OnBarrier` performs
   the same complete FIFO `Journal::write_batch`, drops the owned byte buffers,
   and only then publishes W and returns the charged bytes/records under the
   state mutex. A write error leaves that batch's W unadvanced. No write caller
   can reuse credits while the associated owned payload is still retained.
2. **Write does not secretly request synchronization.** `wait_written` never
   changes R. Status, ordinary reads, dependency receipt capture, and all-Keep
   completion retain the internal `fence()` operation, which only captures A.
   The public `AsyncStore::barrier()` instead captures A and requests that
   fixed ticket under one mutex guard. `wait_durable(t)` requests the same fixed
   t; it does not refresh its target from a moving A. Open/recovery still has
   its preexisting synchronous I/O.
3. **A growing requested prefix cannot make an older waiter chase the tail.**
   The worker services an already-written requested prefix before selecting
   later queued work when D<R<=W. After a finite selected batch completes, it
   reads R while publishing W under the same guard. If R>D it synchronizes the
   captured batch end even if a newer request has increased R beyond that end.
   R stores the greatest request: if a later target beyond W replaces an older
   already-written target before selection, the older target may first pass
   through one subsequently selected finite batch. This is not a guarantee
   that no later queued batch can precede that older target's synchronization.
   A request arriving after this guard is observed on the next iteration; at
   most the finite batch selected in the meantime precedes service. Condvar
   waits and updates use the same mutex, so this handoff has no lost wakeup.
   This is progress conditional on the underlying write/sync eventually
   returning, not a time bound on stalled storage.
4. **The two memory budgets have different meanings.** Healthy EachBatch
   charges A−D through synchronization; healthy OnBarrier charges A−W through
   completed write and buffer release. Thus a one-record queue can admit and
   completely write arbitrarily many successive records while D remains zero.
   OnBarrier does not bound the written-but-unsynchronized prefix, kernel dirty
   pages, WAL growth, total process RSS, or the age of unconfirmed changes. Its
   documentation explicitly permits losing all work after the last confirmed
   D on a machine/power failure. Queue capacity must not be described as an
   RPO or durable-loss bound for this policy.
5. **A sync failure cannot undo a truthful Write result.** The common wait
   loop checks the requested established W/D before a terminal failure. A
   failed sync therefore preserves completed W while refusing new D, and old
   durable receipts remain successful. As in A1, admission owns its acceptance
   before publication; no new late health recheck changes an admitted result
   into a claimed prepublication rejection. Terminal failure drains retained
   buffers and poisons admission, but the worker closure continues owning the
   Journal/directory lock until owner Drop sets closing.
6. **Close has a stronger final obligation than the Write request path.**
   `finish()` captures and waits for one fixed accepted prefix. Consuming
   `close()` invokes it and then joins through Drop. Drop closes admission,
   writes every remaining FIFO batch, and when the queue is empty synchronizes
   any W>D even if no explicit request was previously made. An idle written
   prefix therefore cannot be silently abandoned on normal shutdown. Drop
   cannot report I/O errors; explicit finish/close remains necessary for an
   observable success result. Neither policy promises a bounded shutdown time
   if a storage syscall stalls.
7. **Atomic publication and recovery order are inherited, not redefined.**
   Admission still happens while the existing affected shard locks are held,
   complete transactions keep one frame, and the sole worker keeps FIFO order.
   Earlier buffer release happens after complete OS write and does not alter
   any Store lock or expose an incomplete frame to strict recovery. Durable
   acknowledgement after asynchronous publication remains distinct from the
   original DurableStore's sync-before-publication contract.

The tests cover a one-record budget reused without synchronization,
an active public idle barrier with a lazy internal fence, a fixed first-prefix
sync despite a higher requested prefix, an idle Drop final sync, both policies'
existing failure/panic/old-confirmation cases, and full-store dependent
transaction recovery. The reviewer subsequently parsed the recorded raw logs
and checked all reported counts: debug and release each have 100 passed,
zero failed, five named ignored entries across 15 suites; memory-only has 42
passed, zero failed and zero ignored across 15 suites. The release, memory,
Clippy and formatting command receipts have successful exit codes, matching
log hashes and ordered time endpoints; the separate debug receipt also records
success and the matching log hash. Five ignored fixture/script entrypoints are
retained by name and are not counted as newly executed external acceptance
checks.

[validation/a2-source-audit.json](validation/a2-source-audit.json) records the
independent 57 identity/count/receipt checks with zero discrepancies and has
SHA-256 `c7e068addf2ad4412c28a1eb339c506b05959336b8dff8499df74116d519f54a`.
This review took the shared timing lock and read the source/log evidence; the
reviewer did not run the engine, its tests, a build, or a performance workload.
The later A2 numerical observations are separately assessed in
[MEASUREMENT_AUDIT.md](MEASUREMENT_AUDIT.md); the new original-byte crash audit
follows. Neither is merged into the A1 observation population.

### Four A2 process kills: independent original-byte audit

The reviewer independently read the new external ACK ledgers and the untouched
pre-recovery directory snapshots in `results/sync-policy-crash-v1`. This is
additional evidence with crash ELF SHA-256
`245eef962de2d61ab58d5c4a93996bf8fc8e1b883808fd4603aaf1ccd4b483fe`.
The benchmark/controller identity is distinct from both A1 and its crash oracle.
The shared timing lock was held during this read-only analysis; no engine or
second recovery process was executed by this reviewer.

[validation/a2-crash-audit.json](validation/a2-crash-audit.json), SHA-256
`57b013f48fb89e62e5cbc19394519e8c935b0a75bb4d09973e1cf1447708c2c6`,
records **317,217 checks, zero discrepancies, and 69 input-file hashes**. The
independent byte parser checks magic, full frame length/complement and CRC,
then decodes both Postcard Put operations in every complete transaction. It
checks exact 16-byte keys, every byte of both 64-byte deterministic values,
the sequence/predecessor relation, the previous root before replay, each new
child's uniqueness, and the final root/children/cardinality. The decoded
complete prefix matches the actual recovery oracle's reported prefix.

| Policy / kill target | Complete externally observed ACKs | Observed W | Observed D | Original complete frames / recovered prefix | Lost ACKs | Recovered without ACK |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| OnBarrier Async / 257 | 261 | 259 | 0 | 262 | 0 | 1 |
| OnBarrier Async / 4097 | 4,568 | 4,567 | 0 | 4,569 | 0 | 1 |
| OnBarrier Write / 257 | 260 | 260 | 0 | 261 | 0 | 1 |
| OnBarrier Write / 4097 | 4,099 | 4,099 | 0 | 4,100 | 0 | 1 |

All four children actually reached their target and exited with SIGKILL.
All ACK events are contiguous, and every Write event is covered by W. Across
the four cases there are 9,188 ACKs, 9,192 complete transaction frames, and
18,384 complete Put operations. The original directory and its preserved
snapshot each match every manifest byte length/hash. The recovery working
copy equals the original complete frame prefix; the original bytes were not
replaced by a repaired copy.

Every observed original WAL tail and trailing partial JSON line has length
zero. The improved snapshot procedure therefore preserves inspectable original
tail evidence but does not newly exercise a nonempty torn-tail case. Every D
is zero, so these four observations also do not establish a new nonzero durable
acknowledgement guarantee. Their zero observed loss is consistent with SIGKILL
retaining OS cache; it cannot be generalized to power failure or all future
process kills. Each case's one recovered but unacknowledged transaction remains
explicitly reported.

Three final complete ACK timestamps occur after the parent's signal-send
timestamp (signed ages −19,734 ns, −6,885 ns and −26,700 ns); the remaining
signed age is 189,414 ns. These are retained signal/ACK timing observations,
not process-death times or hard loss-window bounds. Because no ACK is actually
lost here, the observed lost-ACK span is zero and each lost-ACK age list is empty.
