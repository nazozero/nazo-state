# Epoch + sharded WAL crash oracle

Run in this directory with Python 3.12+ (standard library only):

```powershell
$env:PYTHONDONTWRITEBYTECODE = '1'
python -m unittest -v test_epoch_oracle.py
python epoch_oracle.py --output result.json
```

The oracle models two shards and one logical epoch that atomically changes one
record in each. It enumerates the safe protocol's event DAG, all 12 legal event
schedules, all 132 ordered crash cut points, and 144 resulting manifest recovery
choices. Every enumerated safe-protocol outcome recovers a complete generation;
every cut after strong ACK recovers epoch 1. It separately enumerates 16 pairs
of shard storage statuses and 25 possible per-shard latest-valid-frame recovery
outcomes.

## Necessary conditions established by the model

1. **A shared epoch number is only a label.** With shard 0 synced at epoch 1 and
   shard 1 containing only its valid epoch 0 frame plus a torn epoch 1 tail,
   independent per-shard recovery selects generations `[1, 0]`. Both selected
   frames pass CRC, yet the cross-shard logical update is split.
2. **A strong epoch manifest must close over all its data.** Every participating
   shard's complete frame must be written, and its sync must be ordered after
   the write, before the manifest can durably select that epoch. Otherwise a
   valid manifest can select a mixed or missing generation. Recovery must treat
   that manifest as authoritative and ignore newer orphan shard frames; choosing
   each shard's highest CRC-valid frame recreates the mixed-generation failure.
3. **io_uring submission order is not the required dependency.** The minimal
   counterexample submits `write` then `fsync`, observes the fsync CQE first,
   ACKs, then crashes before the write CQE. The `io_uring_enter(2)` manual says
   write and fsync can execute in parallel; enforce the dependency with linked
   SQEs, `IOSQE_IO_DRAIN`, or by waiting for the write CQE before submitting the
   fsync.
4. **Manifest durability has two layers.** This model writes and fsyncs a temp
   manifest, renames it, then fsyncs its parent directory. Between rename and
   directory sync either the old or new name may be recovered, so no strong ACK
   is allowed yet. The Linux `fsync(2)` manual says syncing a file does not by
   itself ensure the containing directory entry is stable.
5. **Keep the prior recovery base until the new manifest is durable.** If it is
   reclaimed before parent-directory sync, a crash may recover the old valid
   manifest after the data it points to has been deleted.
6. **CRC is integrity, not freshness.** A CRC-valid epoch 0 manifest may be a
   legitimate outcome before ACK or a rollback after epoch 1 ACK. The first is
   allowed by the weak acknowledgment contract; the second violates strong ACK
   and is not detectable from CRC alone. This second case assumes external
   rollback or storage violating the successful-sync assumption, outside the
   normal crash cuts enumerated here.
7. **Read-after-write is a dependency edge.** If B reads A's value from shard 0
   and writes shard 1, recovery may not select B while omitting A. A shared epoch
   label does not create that dependency closure; the manifest's selected
   recovery set must include the predecessor.

An immediate ACK and an ACK after complete writes but before sync are both weak.
The first can lose an update that was only queued; the second can lose one that
reached the OS but not stable storage. ACK after rename but before parent-directory
sync is also too early: the new manifest name can be lost, leaving recovery on the
valid old manifest. The user's accepted loss of the latest updates can fit a weak
ACK contract, while a strong ACK has the stricter ordering above.

The minimal strong-ACK ordering represented by the oracle is:

```text
all participating shard writes complete
  -> each shard sync completes after its writes
  -> manifest temp write and file sync
  -> atomic manifest rename
  -> parent-directory sync
  -> strong ACK
```

The previous recovery base may be reclaimed only after parent-directory sync.
Keeping it longer is safe. A weaker immediate or write-complete ACK can still
serve a performance-first contract that accepts losing the most recent updates,
but it must be described as weak; it does not meet the strong-ACK invariant.

## Scope and limits

This is an abstract finite model, not an engine implementation or crash test. A
“sync completed” event means the OS/device contract reported success for that
frame. The oracle does not claim that all filesystems or devices honor the
contract under power loss, measure io_uring performance, test a live kernel,
handle overlapping epochs, or provide anti-rollback protection. The manifest
replace sequence is the explicit temp-file + rename design requested for this
comparison; append-only manifests may have different directory-entry needs.

Sources: [Linux io_uring_enter(2)](https://man7.org/linux/man-pages/man2/io_uring_enter.2.html),
[Linux fsync(2)](https://man7.org/linux/man-pages/man2/fsync.2.html).
