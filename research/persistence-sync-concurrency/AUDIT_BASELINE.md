# Independent persistence audit for #49

Date: 2026-12-01 (Asia/Shanghai). Audited production baseline: `af3f425c13d345e168eddb91dec60ee53baee237` (PR #63). This is a source/protocol review and a set of required executable fault schedules, not a performance result or physical device qualification. No production source was changed by this reviewer.

## Decision

The baseline has caller-driven group commit already. The demonstrated serialization is stronger than a frame-append ordering requirement: the caller takes the entire `Journal` out of `State`, writes a batch, and holds that ownership until `sync_data` finishes. Other callers can enqueue, but cannot append while synchronization is in flight. It is legitimate to investigate concurrent synchronization without changing native memory storage, transaction lock ordering, record framing, or replay order.

A naive release-the-lock / `File::try_clone()` / `sync_data()` patch is **not an acceptable candidate**. On Linux, cloned descriptors share one open file description and its writeback-error cursor. One syscall can consume an EIO while its caller is descheduled before poisoning the store; a concurrent syscall on that shared description can return success. An atomic `failed` flag cannot close the interval before the first thread records the failure.

If the target filesystem demonstrates useful concurrency on the same inode, two narrow routes have been reviewed: pre-opened independent synchronization descriptions, and a draining epoch that withholds acknowledgment until every overlapping sync result has been classified. The latter removes descriptor-pool configuration and the all-open-description error-reporting assumption, and is the parent's current proposed minimal candidate. Each caller or epoch must retain a witness for exactly the complete records covered by its successful synchronizations. Whether either route improves full-engine performance remains unmeasured.

## Baseline invariants verified in source

| Responsibility | Existing mechanism | Constraint on a new implementation |
|---|---|---|
| Conflicting operations | `Store::mutate` and `transact` keep affected shard write guards through `before_publish` | Preserve this lock scope and ordering; persistence work does not require changing the memory engine |
| Transaction atomicity | A transaction is serialized into one `Vec<Operation>` and one length/inverse/CRC frame | Do not split one transaction across independently recoverable shard logs |
| Append order | Queue tickets are assigned under `Committer.state`; the leader drains the whole queue | Keep complete frames in one serial byte order unless a separately proved recovery order replaces it |
| Durable completion | `Leadership.finish` records captured batch end only after `append_batch` succeeds | A successful sync must never complete tickets appended after that sync began |
| Publication | `before_publish` returns successfully before native mutations occur; all affected guards remain held | Returning from append is a durability certificate, not merely successful submission |
| Reads after failure | Durable read checks `failed` while under its shard guard; prepared reads do the same | New failure state must feed the same `Committer::is_failed` path |
| Serialization error | Postcard serialization occurs before journal admission and leaves WAL untouched | Do not poison on pure encoding failure; do not append partial semantic operations |
| I/O error / unwind | Journal is poisoned before mutation; leadership destructor poisons globally and wakes waiters | Every moved-out journal or sync slot requires fail-closed RAII; no waiter can be stranded |
| Checkpoint cut | All shard write guards are held, then journal is acquired; replacement sync -> rename -> directory sync | All prior append callers must have exited; new sync handles must refer to the replacement inode |
| Recovery | Strict magic, length/inverse, payload CRC, typed complete decode; only incomplete final frame discarded | No searching past corruption, no acceptance of gaps inside a single-WAL prefix |
| Writer lifetime | Separate directory lock inode survives WAL replacement and explicitly unlocks on Drop | Sync descriptors must not outlive the owner and accidentally become a second writer |

Source: `src/commit.rs`, `src/journal.rs`, `src/durable.rs`, `src/store.rs`, `docs/semantics.md`, and `docs/convergence/DURABLE_AUDIT.md` at the fixed baseline. The no-change (`Change::Keep`) and zero-key transaction paths return before appending; every ordinary public durable append therefore holds at least one affected shard guard.

## Necessary order versus unnecessary global serialization

For a conflicting pair of transactions, the already-existing shard lock order establishes their logical order. The later transaction cannot observe the earlier transaction's effects before its sync and publication. Independent transactions do not need globally ordered publication to preserve key isolation. The single WAL can nevertheless retain a total append order as a cheap recovery representation.

With ordered complete frame writes and a successful sync invoked after frame end `E`, the sync can certify that pre-existing prefix under the OS/filesystem contract. It cannot certify arbitrary frames appended while it was running. Out-of-order sync completions therefore require either per-batch/per-caller completion or a monotone watermark derived from the captured pre-sync end; assigning `completed = next_ticket` on return is invalid. If a later successful sync certifies a larger captured prefix, an older success must not move the completion watermark backward.

Releasing shard guards before the sync would change the existing visibility contract. Releasing journal append ownership is the narrow change being investigated; releasing logical transaction protection is not required.

## Linux error-cursor counterexample

The following schedule is permitted by the documented writeback-error reporting mechanism and must be ruled out by protocol, not by favorable scheduling:

1. A appends complete frame A using the shared WAL description.
2. Kernel writeback encounters EIO for that WAL. The frame's durable bytes are not established.
3. A's `fdatasync` observes/consumes the error on the shared description. A is stopped before the application stores `failed = true`.
4. B appends complete frame B and invokes `fdatasync` through the same description or a `dup`/`try_clone` of it.
5. No new error is recorded. B's syscall can return zero because the shared cursor already advanced.
6. B observes the still-false application flag and acknowledges.
7. A resumes and records failure.

B's successful return is not a trustworthy certificate for an intact recovery prefix in this schedule. A newly opened description created at step 4 is also insufficient: the new error cursor may start after the already-consumed failure. Merely moving the atomic store before acquiring `State` reduces one interval but does not eliminate the return-to-userspace/preemption interval.

The kernel VFS document describes error reporting to all open file descriptions, and once-per-description reporting after an error is observed. Rust documents that `try_clone` shares the underlying file handle. These facts support the counterexample; this audit did not inject a real kernel writeback error.

- https://docs.kernel.org/filesystems/vfs.html#handling-errors-during-writeback
- https://docs.kernel.org/core-api/errseq.html
- https://doc.rust-lang.org/std/fs/struct.File.html#method.try_clone
- https://man7.org/linux/man-pages/man2/open.2.html
- https://man7.org/linux/man-pages/man2/fsync.2.html

## Minimal independent-description protocol

Prerequisites: measured same-inode benefit, an explicit bounded concurrency choice, and the same controlled-directory assumptions as the baseline. Do not silently select a parallel WAL topology from one synthetic device result.

1. During open/recovery, obtain the normal directory ownership and existing file/directory synchronization. Open all synchronization descriptions independently against the same `state.wal` inode, before publishing the store handle. Do not construct this pool with `try_clone`.
2. Acquire an available sync slot before starting its next synchronization. A slot cannot be reused until its previous syscall result has been classified. Failure permanently poisons the store before returning the slot or waking a waiter. A sync-slot guard poisons on unwind.
3. Preserve a short exclusive append section that writes every header and payload completely and in order. Partial writes, EINTR, zero progress and write errors retain the baseline handling. The write guard must not be released as healthy after a partial frame error.
4. Capture that caller/batch's last complete append ticket/end. Release append ownership, then call `sync_data` on the independent description. This permits another caller to append and synchronize against the same inode.
5. On success, certify only the captured range/prefix and recheck global failure before admitting successful completion. On failure, poison globally, wake all waiters, reject future calls, and require close/recovery. The existing contract permits a concurrent failure to begin after a method's final healthy check; it does not permit a known error to be forgotten.
6. Keep each public caller's shard guards through step 5 and native publication. Per-caller successful sync avoids adding a new durable-prefix gap tracker; preserving batching may need more bookkeeping and must justify its cost.
7. Checkpoint holds every shard exclusively, verifies no queued or in-flight journal work, creates and syncs the replacement, renames and syncs the directory, and rebuilds the entire independent descriptor pool against the replacement inode before permitting another append. Reopening even one pool slot unsuccessfully leaves the store failed. Old-inode sync success cannot certify a new-inode append.

Why the pool closes the cursor race: every description existed before any candidate write and retains its own observation cursor. If an earlier description consumes an error while its caller is paused, another description must still observe that error. Slot exclusivity prevents two threads from consuming through one cursor concurrently. Permanently poisoning before reuse prevents a failed slot from becoming a fresh successful observer. This argument depends on the documented filesystem error-reporting contract, just as the original ACK guarantee depends on its sync contract.

This proof is specific to filesystems using Linux's generic all-open-description error reporting. The Linux manual explicitly notes that filesystems such as NFS may track the description responsible for the failed writes. A set of sync-only handles while writes all use a fifth description needs filesystem-specific review; generic Linux VFS behavior must not silently become an all-filesystem promise. Writing a caller's frame through its leased independent handle (under the append lock, using an appropriately managed append offset) associates that caller's writes and sync with one description, but prefix-error propagation still requires review on filesystems with different reporting. Target ext4 evidence should be identified as such.

A shared-description alternative closes admission for an epoch and withholds all epoch ACKs until every overlapping sync has reported success. Merely waiting for earlier append tickets is not sufficient, because a later overlapping sync can consume the error first. Such a full epoch drain may negate some concurrency benefit, so it requires full-engine measurement rather than an assumed speedup.

## Draining-epoch alternative: independently checked proof obligations

The parent proposes retaining one WAL and one shared open description, with `active`, `sealed`, and the existing ticket/completion state:

1. A caller waits while the current epoch is sealed. Admission and complete frame append are serialized. Every admitted caller increments `active` before it can run unlocked synchronization and receives a ticket in the same order as its WAL frame.
2. The caller releases the append/state lock and invokes `sync_data` concurrently with other admitted callers.
3. The first returned synchronization closes epoch admission under the same state mutex (`sealed = true`). Every member eventually classifies its own result and decrements `active`.
4. The last member may advance `completed` to the closed epoch's final ticket only when every member succeeded and the store is healthy. It unseals admission and wakes waiters in the same state transition. An error or unwinding poisons, wakes waiters, and prevents success.
5. Callers with classified successful sync still wait for epoch completion before publishing. No new epoch begins while any old-epoch sync result remains unclassified.

This closes the shared-cursor counterexample: the thread that consumed EIO remains an active obligation even if it has not returned to userspace or acquired the mutex. No member can ACK before that obligation is resolved. Every full epoch frame has at least its own sync invoked after its complete append; if all return success, all epoch frames have durable certificates under the baseline sync contract.

Required implementation details:

- `active` counts all admitted members, including a member that has not yet started its sync. If append ownership is moved out of `State`, sealing must not block such a member from completing its own append and sync. Otherwise its obligation prevents epoch completion while it waits for that same completion. Keeping the short frame write under the state mutex avoids this admission corner.
- Store the epoch's exact final ticket when sealed, or ensure `next_ticket` cannot change until epoch completion. Do not infer coverage from a counter after admitting new work.
- Result classification, membership decrement, completion, and reopening admission must be one coherent mutex protocol. A member's RAII guard must not decrement twice or reacquire the same mutex from Drop while its caller still holds it.
- No new logical lock is acquired after journal admission. Existing public callers already hold their complete shard set, so waiting for other epoch members introduces no cycle with newly blocked transactions or checkpoint's ordered all-shard acquisition.
- Do not let success in one old epoch bypass global poisoning while another result from that same epoch is pending. An operation may still race an unrelated failure that starts after its final healthy check, exactly as documented by the baseline.
- Do not retain the old leadership wording that implies one in-flight sync. Checkpoint's condition becomes queue/admission idle and `active == 0`, with the existing all-shard exclusion preserved.

Source/protocol verdict: **no counterexample found under these conditions**. This is not a liveness guarantee under a thread that never runs again, a proof about a faulty filesystem, or a performance recommendation. A fully draining epoch can inherit its slowest member's latency and can issue more sync syscalls than the current group commit; those costs must appear in the candidate's CPU and tail measurements.

## Mandatory adversarial correctness cases for a candidate

| Case | Controlled schedule / injected fault | Required observation |
|---|---|---|
| No early completion | Hold A's sync after its captured end; append B | A success cannot ACK B unless a separate qualifying sync covers B |
| Reverse completion | A starts sync, B starts later, B returns first | Both own tickets eventually finish; completion counters never regress |
| Shared-cursor negative control | Model one EIO consumed by A; pause before userspace poison; let B sync | `try_clone` version must fail the oracle; independent-open version must reject B |
| Late-open negative control | Open B's descriptor after A consumes EIO | Demonstrate why fresh per-call opens do not prove safety |
| Partial append | Header short write, payload short write, EINTR, zero write, EIO | No successful completion of the partial frame; fail-stop/wakeup, tail recovery only where allowed |
| Concurrent sync failure | One sync returns EIO while other slots are active | No post-observation ACK; all waiters terminate; all APIs report failure; reopen preserves acknowledged state |
| Error result uncertainty | Fail after complete write or successful physical sync but before app success | The operation may recover; caller must not infer absence from Err |
| Unwind | Panic after slot acquisition, after full append, during result bookkeeping | Slot ownership is not leaked; all waiters wake and store fails closed |
| Mixed transactions | Same-key updates, independent writes, cross-shard two-key/greater transactions | Oracle observes no partial transaction and replay matches a legal conflict order |
| Checkpoint exclusion | Pause sync while checkpoint tries every shard; then reverse roles | Checkpoint cannot cut away in-flight ACK dependencies; no later write targets old inode |
| Checkpoint fault boundaries | Temp write/sync, rename, directory sync, each replacement slot open | Errors poison; crash/reopen chooses a complete old or complete new image plus valid subsequent WAL |
| Concurrent ACK crash | External ACK ledger from multiple callers, killed at varying completed counts | All ACKed transaction IDs and complete payloads recover; extras limited to actual in-flight complete records, no serial-writer +1 assumption |
| Strict recovery | Torn tail, full bad CRC, invalid length inverse, typed trailing bytes | Only incomplete final record discarded; complete corruption is rejected |
| Existing behavior | TTL restart/renewal, rejection Drop, prepared read failed state, one-directory owner | Existing public contracts still hold without memory-engine edits |

The fault model/controller must label synthetic cursor consumption as a protocol test, not a demonstration of an actual device/kernel fault. Existing process-kill tests do not certify power-loss recovery. A concurrent crash oracle must not reuse #64's serial writer rule `ACK_count + 1`: multiple calls can be in flight and ACK output order can differ from WAL order.

## Independent concurrent-crash oracle design

Final-value equality alone cannot prove every acknowledged mutation survived when later updates overwrite the same keys. A suitable correctness-only fixture adds a unique durable transaction witness and companion alongside the ordinary mutable keys; this does not belong in the performance workload.

- Each caller uses unique `(worker, sequence)` transaction IDs and emits a flushed `START id` before invoking the API. Exactly one operation is in flight per caller. After a successful API return it emits a flushed `ACK id`.
- A four-key transaction modifies two workload keys and writes two fresh witness keys. Its witness encodes the ID, both workload keys, both predecessor version IDs observed inside the callback, and the full new payload or its reproducible encoding. The companion uses a distinct complete payload that can be regenerated byte for byte.
- Use both independent key pairs and overlapping cross-shard pairs. The latter connect per-key histories without changing the memory engine. Initial values use a distinguished predecessor ID zero.
- Parent kills after predeclared ACK thresholds, requires a SIGKILL exit, drains stdout completely, and only accepts complete records. Reopen in a fresh process and enumerate the known finite test keyspace.
- Every ACKed ID must have both full witnesses; every recovered witness ID must belong to START; no ID may have only one witness. Recovered unACKed records are allowed, but only for actual in-flight calls.
- Reconstruct each key's predecessor chain from recovered witnesses. Every non-initial predecessor must exist, each predecessor may have at most one successor on a key, and the combined dependency graph must be acyclic. Evaluate any topological order and compare every final workload value byte for byte. This checks conflict-order preservation and dependency closure while allowing independent transactions to complete in either order.
- Do not assume numeric ID order equals commit order; ID allocation precedes lock acquisition. Do not compare crash state to the last observed stdout ACK alone. ACK emission may lag a completed operation, and another writer may append later while that stdout emission waits.

A separate direct-journal crash fixture may inspect exact complete frame payload identities and ordering. Keep its claim separate from public typed-store recovery. Repeated replay/checkpoint/reopen should yield the identical complete state and no duplicate application of a transaction.

## Current scope and handoff

No measured performance recommendation yet. The #64 four-file parallel result does not by itself certify same-inode concurrent sync benefit. The parent team's device probe must discriminate same-inode and separate-file concurrency before selecting an implementation. Keep the baseline and all previous rejected S/U candidates intact as evidence.

If a candidate uses partitioned logs instead, this audit's independent-description argument is not a complete recovery proof. That design needs durable lane membership, complete transaction placement, a recovery order that preserves cross-lane conflicts, checkpoint epochs, and protection against missing earlier lane records. It must not reuse Kevy's demonstrated partial cross-shard recovery as an equivalent transaction baseline.
