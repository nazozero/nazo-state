# Final convergence: persistence and recovery review

Reviewed 2026-11-30 (Asia/Shanghai). Input: F9 production source recovered from
F11 `219d81f8ed70c094704613286df8cb7bf2f98ca6`; final candidate is the separate
`convergence/42-final-engine` checkout. This review concerns `durable.rs`,
`commit.rs`, `journal.rs` and their relationship to Store publication. It is a
source review and targeted real-syscall regression check, not a full final audit
or hardware power-loss certification. No performance experiment was run.

## Confirmed finding and narrow repair

**F-D1: successful retry could omit a required directory-name sync.**

Original `journal::create_directory` synchronized only parents of paths newly
created by that invocation. The observable failure sequence was:

1. `open(a/b)` creates `a`.
2. `fsync(a.parent)` returns EIO; open returns an error, but `a` still exists.
3. A second open only finds `b` missing, synchronizes `a`, then synchronizes the
   WAL and containing directory and permits a successful mutation ACK.
4. The failed `fsync(a.parent)` is never retried. Synchronizing `a`'s contents is
   not the same operation as synchronizing the name `a` in its parent.

The same source-level omission applies after a process stops between mkdir and
its parent sync. A successful return cannot assume an existing name was made
durable by an earlier failed invocation. This is a gap in the documented durable
acknowledgement contract under the operating system's sync guarantees; the
experiment does not claim to have observed real data loss following power loss.

The fix remains entirely in the open path: after directory creation and
canonicalization, synchronize every parent in the canonical ancestor chain.
`Journal::open` then performs its existing WAL and containing-directory syncs.
This adds no record metadata, background task, ordinary-operation branch, WAL
frame change, or checkpoint strategy. Startup now requires directory-open/sync
support throughout that ancestor chain, and pays those cold-path syscalls. It
fails closed if one fails. No throughput improvement is claimed.

The operating-system distinction is specified by the Linux man-pages project:
https://man7.org/linux/man-pages/man2/fsync.2.html (DESCRIPTION, parent-directory
entry durability). Do not describe the new test as a physical durability test.

### Executed positive and source-negative checks

`tools/acceptance/check_directory_sync.py` compiles a correctness-only fsync
interposer and an ignored public-API test helper. The first real fsync of the
selected parent returns EIO. Other calls execute the actual fsync. The helper
retries open, writes a value, records an ACK, closes and reopens the store, and
asserts the recovered value. The controller checks syscall events before ACK.
The interposer is never used in performance runs.

| Source | Observed selected-parent sequence | Gate |
| --- | --- | --- |
| Original F9 journal SHA256 `24b4544f0ef929ca688fe9eb210716809c1e836a78d1a7de12f3f4968a311a45` | injected-eio → ack | FAIL at the intended missing-resync assertion |
| Corrected journal SHA256 `45fd1ace73856cc7e78b9d2cafdcb347c30efaa2a8163055893c536571da92a9` | injected-eio → successful-resync → ack → successful-resync | PASS; recovered key 1 has value 7 |

Both used exact Rust 1.100.0, real files, the public DurableStore API and the
shared cooperative timing lock. The source-negative test used a disposable copy
with only journal.rs replaced by original F9. Both helper executables exited
successfully; the controller rejected the old source for the intended semantic
omission, not compilation failure or timeout. Receipts are
`evidence/directory-sync-fixed.json` and `evidence/directory-sync-negative.json`.
They bind source files, compiler identity, helper ELF hash, exact commands and
events. The compact receipts are retained in the evidence directory.

Reproduce after sourcing the Rust toolchain environment:

```bash
flock /tmp/nazo-state-round5-timing.lock python3 tools/acceptance/check_directory_sync.py --output /absolute/new/directory-sync.json
```

Linux, a C compiler, dynamic loading and `/proc/self/fd` are required for this
particular gate. An unsupported environment must be reported as blocked, not
counted as passing or used to disable persistence checks.

## Production invariants rechecked

| Concern | Source and reasoning | Assessment |
| --- | --- | --- |
| Serialize before journal ownership | `DurableStore::append` encodes owned bytes before calling Committer. | Serde/deadline errors have not changed the WAL. Logical interior mutation by a serializer is forbidden by the generic-value contract. |
| Atomic transaction frames | `DurableStore::transaction` encodes all non-Keep changes into one vector; `Journal::write_frame` writes one length/inverse-length/CRC32 frame. | Grouping several transactions for one sync does not merge their atomicity units. |
| Sync before visible publication | Store retains all affected shard guards across the fallible before_publish hook; Committer returns only after its own ticket is complete. | Ordinary readers and overlapping transactions cannot observe an unsynced publication. |
| Group commit and ordering | `Committer::append` assigns tickets and extracts an entire pending queue under one mutex; only one caller owns Journal; completion advances only after successful sync. | Spurious wakes never mean acknowledgement. Calls sharing a shard cannot be simultaneously eligible for out-of-order publication; disjoint calls commute. |
| Overflow | Ticket uses checked_add; recovered deadline uses checked_add; frame conversion checks usize. | Ticket exhaustion rejects before queueing; no wraparound or WAL append is permitted. |
| Fail-stop and unwind | Journal poisons before I/O; Leadership restores ownership, sets failure and wakes followers on error/unwind. | Pending calls fail instead of hanging or publishing after observing failure. An error can still describe a transaction present after recovery. |
| Read health | Both ordinary and prepared durable reads check journal health while protected. | Health is a point-in-time observation; a concurrent later I/O failure cannot retroactively cancel an already running read/callback. |
| Checkpoint lock ordering | `DurableStore::checkpoint` takes all shard write guards in global order, then journal ownership. Writers retain a shard through publication. | No writer is active/queued when checkpoint has all shards. No journal→shard inverse acquisition exists. |
| Checkpoint replacement | temp write → temp sync_all → same-directory rename → directory sync_all → adopt replacement. | Errors poison; a leftover temp is never automatically promoted. Original all-shard exclusion remains; rejected U checkpoint alternatives are not merged. |
| Directory ownership | A separately held `.lock` inode survives WAL inode replacement; lock acquisition precedes recovery. | Cooperating writers exclude one another. The application must not replace the lock or rewrite the directory concurrently. |
| Recovery | File magic/version, inverse length and CRC checks precede replay; payload is fully typed-decoded with no trailing bytes; the recovered store is private until open returns. | An invalid payload/corruption fails open, never publishes partial recovery. Only incomplete final frames are truncated; the file is then synced before a writer is returned. |
| TTL recovery | Absolute deadlines are mapped through a wall/monotonic pair; expired Put deletes the prior incarnation. | Expiration cannot revive an older value. Time across restarts assumes a trustworthy wall clock; memory visibility remains monotonic. |
| Native value identity | set_expiration journals a complete Put from the protected live value before altering its deadline. | No clone/decode/replace of native V is introduced by renewal. Failed serialization leaves value/deadline unchanged. |

No other confirmed production durability bug was found in this review. That is
not proof that no bug exists. Parent's final complete-source validation and V's
independent audit remain separate deliverables.

## Required final correctness and recovery acceptance

Every gate must bind the final source manifest and actual executable. Historical
results establish prior evidence; they do not become executions of the final
candidate merely because much of the source is unchanged.

1. Run normal all-feature debug/release tests and no-default-feature tests.
   Preserve the existing journal frame/tail/corruption tests, Committer queued
   caller/one-sync/failure/unwind/ticket-overflow tests, typed persistence tests,
   TTL durable tests, native lifecycle tests and process-kill tests. The ignored
   entries are child entrypoints, not untested ordinary tests; count them clearly.
2. Run the new directory-fsync retry gate. In a disposable negative source copy,
   restore original create_directory and require the controller's explicit
   missing-resync failure. No requirement to keep an additional production mode.
3. For process-kill qualification collect complete acknowledged operation IDs,
   continue collecting buffered complete ACK lines after killing/reaping, and
   verify that every ACK survives. Unacknowledged operations may recover wholly
   present or absent. Two-key consume/receipt transactions must never recover
   one side only; use changing key-specific payloads and exact final-state checks.
4. For checkpoint boundary qualification use actual temp-file sync and rename
   gates, not elapsed sleeps as proof of a syscall boundary. Cover before temp
   sync, after temp sync/before rename, and after rename/before directory sync;
   validate both ACK lower bound and multi-key consistency. Inject EIO at append
   sync and checkpoint replacement sync/rename/directory-sync; every follower
   must finish with error once failure is observed, with no subsequent mutation
   ACK from the poisoned handle. Keep each stage's execution status explicit.
5. Replay every tested final-frame cut, complete checksum damage, invalid typed
   payload/trailing bytes and successful write after incomplete-tail repair.
   Preserve corrupted files on corruption failure; never silently repair CRC
   failures. A malformed complete length/complement must be rejected.
6. Retain schema/clock/resource/trust boundaries below. Release approval cannot
   infer untested physical power-loss behavior from successful SIGKILL tests.

The original repo contains executable coverage for items 1, 3 and much of 5.
The new check executes item 2. U9 independently executed ten I/O gate cases and
49 recorded conditions at `8b6db7ed8535135e0b1b342f76215fc071202954`, including
baseline and rejected checkpoint-candidate controls, six SIGKILL cuts and EIO.
Those remain historical, with distinct source and executables. The full current
cross-competitor item-4 campaign is a qualification task; this review did not run
it and does not mark it passed.

## Fair persistent comparison contract

Successful sync-on-ACK single-key byte operations can be compared when Nazo uses
DurableStore, official Kevy uses its documented Always mode, and Redis/Valkey use
effective `appendonly yes`, `appendfsync always`, `no-appendfsync-on-rewrite no`,
`save ""`, no memory eviction and the declared rewrite policy. Read CONFIG GET
back and archive it. Pin exact versions/SHAs and use comparable storage paths.
Periodic/background sync must not be labeled equivalent. Disabling rewrites is
a valid append-only panel only if all competitors use the same maintenance
scope; maintenance-inclusive results require a separate panel.

Before extending equivalence beyond successful ACK, independently audit and
fault-test each competitor's pre-publication ordering, I/O failure semantics,
same-shard/cross-shard transaction capability, TTL resolution and wall-clock
behavior. A benchmark cannot make unsupported Kevy multi-key or failure behavior
equivalent by wrapping a weaker API. Report unsupported contracts explicitly.

Use native byte API comparisons for Nazo/Kevy, and a separate deployment panel
for Redis/Valkey's TCP API. Charge the client and server CPU/PSS and their total
allocated cores. Single-process native CPU is not directly comparable to server
CPU alone. An identical single-key success result does not prove identical
crash/failure semantics, power-loss behavior or multi-key isolation.

## Remaining documented boundaries

- CRC32 detects accidental corruption; it is not authentication. State files and
  directory ownership are trusted local inputs. Hostile file replacement,
  malicious symlinks and unauthorized writers are outside the filesystem
  ownership contract; process permissions must enforce that trust boundary.
- Recovery bounds payload allocation by actual remaining file length and checked
  address-space conversion, but there is no hostile-input allocation cap or
  global memory quota. Large valid records/checkpoints require sufficient memory.
  Resource limits belong to the embedding application/deployment; do not imply a
  bounded-memory recovery guarantee or add a speculative policy during convergence.
- The same compatible serde schema is required across reopen. There is no schema
  migration/version negotiation. Serialization/Hash/Eq/Drop must respect the
  documented no-reentry/no-panic/no-logical-mutation rules.
- Checkpoint retains every shard lock while encoding and synchronizing. This is
  an explicit operational pause; U8/U9 did not justify replacing it by their
  candidates. It has no role in memory-only mixed20 runs that never call it.
- Persistent ACK relies on honest filesystem, kernel, device and controller
  synchronization and durable mount/path availability. SIGKILL preserves kernel
  caches; it cannot certify a physical power interruption. Final wording must
  preserve that limit.

Historical source references: `docs/persistence-review.md`, `docs/semantics.md`,
U9 `research/tail-stability-round9/SOURCE_AUDIT.md` and `DURABILITY_RESULTS.md` at
`8b6db7ed8535135e0b1b342f76215fc071202954`; #49 rejects WAL/group-commit candidates
without full acceptance. This review does not adopt any of those experiments.
