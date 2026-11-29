# Early durability gate: synchronize before exposing a Local Seal repair

This is a bounded experiment attached to the fourth-round hardware research.
It adds `prototype/src/durable.rs` and an independent crash-prefix model. It
does not modify the accepted parent, the Local Seal decoder, the group
representation, or the engine core.

## 1. The discovered integration trap

`group::Repair` is not a private prepared plan. Creating it reserves a pending
operation, and its destructor completes every remaining installation and the
final seal. Therefore this apparently reasonable sequence is **incorrect**:

1. Create a repair with `begin_group(next)`.
2. Write and synchronize its recovery record.
3. On synchronization error, return the error and let local variables drop.

Step 3 drops the repair and publishes the new group even though the sync
failed. The bug exists even if the caller never intentionally executes the
final seal. It is the interaction between finish-on-drop semantics and the
durability boundary, not a failure of the local residual theorem.

`negative_control_repair_before_failed_sync_still_publishes_on_drop` executes
this exact failure with the actual group type: it installs one correction,
injects a sync error, drops the repair, and observes the new visible group
while the mock journal's stable length remains zero. The test passes only
when this unsafe control really exposes the new state; it is not an accepted
protocol.

## 2. Minimal positive protocol

For the current serial writer, fixed group and exact scalar state, the
positive experiment is:

1. Execute any user preparation exactly once and obtain all next values.
2. Detect no-op, generation exhaustion, record-size overflow and allocation
   failure before appending an intent.
3. Encode the complete next logical group into private bytes.
4. Append those bytes and require `sync_data()` to return success.
5. Only now call `replace_group(next)`, allowing its finish-on-drop policy.
6. Acknowledge only after the sealed publication completes.

`SyncedGroup<J,K,RA>` owns the only group writer and does not expose a raw
writer or repair. Its private current array supplies exact no-op detection
and callback inputs. On this fresh-journal prototype, every nontrivial log
record corresponds to exactly one group generation, so a single sequence
counter checks the 31-bit horizon without a redundant generation counter.
No-op operations append nothing and remain valid at exhaustion.

All record allocation happens before append. The group type allocates its
shared storage before the initial checkpoint is synchronized. After a
successful operation sync, group preparation uses fixed arrays, bounded
indexing and arithmetic, and invokes no user callback or allocator. Its
generation check must succeed under the wrapper invariant. A defensive
`DurableButUnpublished` outcome still names the correct recovery semantics
if a future group implementation invalidates that invariant; it must not be
misreported as an abort. Process termination or resource exhaustion after
sync is also handled as an interrupted durable intent.

The Rust `Journal` adapter performs real `File::write_all` and
`File::sync_data`. The injectable in-memory adapter gives explicit append
and sync failures; it is used only in tests. Custom adapters must satisfy
the declared successful-sync contract and exclusive ownership of the log.
The constructor requires a fresh empty journal positioned at its beginning.
Concurrent external modification and journal cursor changes are outside the
experiment's contract.

## 3. Acknowledgement, uncertain error and recovery semantics

An **acknowledgement** is a successful changed-operation receipt returned
after both sync and sealed publication. It promises that the recovery log
contains the exact new logical state under the declared persistence model.

An append or sync error has an **uncertain durable outcome**. The live group
stays old because no repair has been exposed, but a complete record might
nevertheless survive. Recovery is allowed to replay it. Such an error does
not promise rollback or no effect after restart. This qualification is part
of the API contract, not an after-the-fact explanation for missing durability.

From the first append attempt until a successful acknowledgement, the writer
is marked stopped. Any append error, sync error or unexpected publication
failure leaves it stopped; further publication is refused. This avoids
silently appending beyond an invalid or uncertain tail. The implementation
does not rerun the user's callback during recovery: it logs complete prepared
values, so replay does not violate FnOnce by repeating user code. External
side effects performed inside the callback and client-request deduplication
remain outside this scalar experiment.

For an operation from old state O to new state N, the crash contract is:

| Crash/error boundary | Live visible state before crash | Permitted recovered state |
|---|---|---|
| Before append | O | O |
| Partial or complete append, before successful sync | O | O or N, depending on complete surviving intent |
| Append/sync error, domain stopped | O | O or N; no success acknowledgement |
| Sync success, before any installation | O | N |
| Sync success, during unsealed corrections | O | N |
| After final seal | N | N |
| After acknowledgement | N | N |

The old-before-crash/new-after-recovery case is deliberate: the durable
intent is irrevocable even if its volatile publication was interrupted.
Before the crash, a reader that returned O can be ordered before completion
of that pending operation. After a returned uncertain I/O error, recovery may
decide the uncertain operation in favor of N. An API promising definitive
abort on that error requires a different durable decision protocol.

## 4. Experimental records and recovery parser

This work does not propose a new log format. A fixed test record contains a
four-byte marker, little-endian sequence, K exact `u16` values and standard
IEEE CRC-32. Its size is `16+2K` bytes; for the K=3 controls it is 22 bytes.
Sequence zero is the initial checkpoint. Subsequent records must be
consecutive. The parser stops at the first incomplete, CRC-invalid or
out-of-sequence record; it never skips damaged bytes looking for later ones.

CRC-32 is an error-detection control, not an authenticated or collision-free
proof against arbitrary corruption. The formal crash model below assumes a
surviving byte prefix; it additionally checks all single-bit changes to one
finite record. Torn sectors with arbitrary byte mixtures, multi-sector
reordering, malicious alteration and storage that violates successful sync
are not covered by those checks.

The parser returns the latest valid logical group and its valid byte count.
It does **not** return a ready-to-append writer. To reuse the same file after
an error, a future recovery path must repair/truncate the tail and obtain
the required synchronization success before append, or atomically install a
new durable checkpoint log. That recovery writer and crash-safe truncation
protocol are intentionally not implemented here.

The negative control `negative_control_appending_after_broken_tail_loses_later_record`
places a seven-byte prefix of record 1 before complete record 2. Recovery
stops at record 1 and returns the checkpoint. A caller that continued after
the first error, then synchronized and acknowledged record 2, would lose an
acknowledged value. Fail-stop is the minimal policy that excludes this case
without pretending to solve log repair.

## 5. Generation restart and native values

After process death, no in-process reader from the old incarnation survives.
Recovery reconstructs the logical array and creates a fresh group with each
value in its base, zero delta, zero generation and zero seal. It does not
reinterpret wrapped 31-bit tags or memcpy an old partially installed image.
The new publisher begins its own finite generation budget. An actual durable
restart must also establish a fresh checkpoint/log identity or correctly
continue the prior sequence; the smoke test demonstrates only reconstruction,
not an in-place append-after-recovery protocol.

This reset argument is specific to process restart. A paused live reader is
not dead and cannot be ignored when reusing generations or storage. The
existing live-reader ABA and lifetime counterexamples remain in force.

Native payloads are not serialized by this experiment. To publish a native
handle durably, all referenced payload records and identities must become
recoverable before the handle intent can be acknowledged. Heap addresses
cannot serve as restart identities. The logged information must suffice to
rebuild native ownership and stable allocations, and runtime reclamation must
still respect old guards. These obligations are separate from the scalar
sync-before-seal order established here.

## 6. Executed evidence

### Independent finite crash model

Command:

```sh
python3 research/hardware-local-seal/scripts/crash_model.py \
  --output research/hardware-local-seal/results/crash-model.json
```

The Python parser uses `zlib.crc32`, independently of the Rust CRC routine.
The run accepted **581** positive crash cases across preparation, partial
append, append failure, sync failure, successful sync, two corrections, seal
and acknowledgement. Of these, **573** recovered O and **8** recovered N;
no case with visible or acknowledged N recovered O. It also checked all
**22** incomplete intent lengths and **176** single-bit corruption controls.

Three retained negative histories exhibit:

1. `begin_group -> failed sync -> Drop commits` publishing non-durable N.
2. A claimed rollback after sync error contradicted by a surviving complete
   intent that recovers N.
3. An acknowledged successor appended beyond a damaged tail being lost.

These counts are finite model instances, not crash injections into a storage
device, and repeated variants must not be counted as independent hardware
evidence.

### Executed Rust and real-file controls

Six focused Rust tests passed under **Rust 1.100.0 / Edition 2024**, including
all tests named above, the FnOnce preparation panic, the pre-append generation
exhaustion check, a failed-sync/failed-append fail-stop matrix, and a real
`File::sync_data` smoke test. The latter creates a file, synchronizes the
initial checkpoint and a replacement, closes/reopens it, parses the new
state, and rebuilds a generation-zero group that accepts another replacement.

The initial focused compilation used a temporary harness importing the
unchanged group module and `durable.rs`. Once registered by the integrating
agent, the reproducible crate command is:

```sh
cargo +1.100.0 test \
  --manifest-path research/hardware-local-seal/prototype/Cargo.toml durable::
```

The real-file test did **not** kill a process, reboot the VM or remove power.
It provides execution evidence for the ordering and parser plumbing on the
current filesystem; it does not establish persistence on a physical device.

## 7. Hardware hypothesis and next bounded experiment

In this sequential synchronous path, the paid stages are preparation,
record append, sync wait and volatile publication. The current wrapper
deliberately starts shared installation only after sync, so readers can
continue interpreting the old committed group during the I/O wait without
observing a pending repair or polling a shared persistence flag.

Testable hypothesis: under a delayed sync, this staging keeps reader retry
rates at their quiescent level until actual installation begins. Compare it
with a carefully declared preinstalled version under the same injected sync
latency and request stream. Measure reader retries and tail latency, not
only writer throughput. The unsafe drop-on-error variant remains a negative
control and cannot become the faster comparison candidate.

A second hypothesis is that small volatile publication savings are hidden by
the synchronous storage boundary. Measure sync latency, preparation and
publication separately before claiming a durable-engine advantage. No disk
latency or fsync-throughput conclusion follows from the current smoke test.

## 8. Primary platform sources and persistence-domain limits

- Rust `File::sync_data` documentation:
  <https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_data>.
  It distinguishes content synchronization from optional metadata work and
  notes platform-dependent implementations. Live documentation was 1.100.1;
  all code here is compiled with the requested 1.100.0 toolchain.
- Linux `fsync(2)`/`fdatasync(2)` documentation:
  <https://man7.org/linux/man-pages/man2/fsync.2.html>.
  Necessary retrieval metadata, including changed file length, is part of
  fdatasync's documented boundary; making a new filename durable also needs
  the appropriate directory synchronization. This prototype does not claim
  crash-safe creation or replacement of its directory entry.

An accepted production persistence contract must identify filesystem,
virtualization, device caches, flush support and recovery namespace behavior.
The present result is narrower: the finish-on-drop trap is reproduced, a
sync-before-repair protocol avoids it, and the earliest crash semantics are
explicit before the concurrent representation is developed further.
