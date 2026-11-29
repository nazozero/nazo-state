# Independent persistence correctness review

Reviewed production source: `93af9d04ef24ed2d861cefd7aeef18f4f89dc821`.
The exact production source and test dependency lockfile SHA-256 values are in
[`RESULTS.json`](RESULTS.json). Rust: `1.100.0 (0ef1bc386 2026-11-09)`.
No production source was modified by this review.

## Result

All 18 public-API syscall fault cases passed. Each injection must leave a receipt
file proving that the selected call was intercepted. The runner fails if a core
source file changes during execution. The C shim compiled with
`-Wall -Wextra -Werror`; the Rust harness passed strict Clippy.

| Boundary | Cases | Checked outcome |
| --- | ---: | --- |
| Append and checkpoint `writev`: 7-, 20-, 23-byte short result; `EINTR` | 8 | Same complete frame and exact recovered state; successful return |
| Append and checkpoint `writev`: zero, immediate `EIO`, partial 23 bytes then `EIO` | 6 | Correct error kind, fail-stop API and retained directory lock; no partial recovered transaction |
| Append `fdatasync` `EIO` | 1 | No acknowledgement, fail-stop API; complete unacknowledged transaction recovered, as permitted |
| Replacement `fsync`, rename and directory `fsync` `EIO` | 3 | No acknowledgement, fail-stop API, old acknowledged state recovered; subsequent append/checkpoint succeeds after reopening |

The fsync-error case is a concrete reminder that `Err` does not prove absence:
the transaction was fully written before the injected sync failure, remained in
the kernel cache and replayed on reopen. Treating every failed call as safe to
retry would weaken the existing contract.

## Source findings

The vectored write change preserves the exact 20-byte frame header, inverse
length, payload CRC and payload encoding. It neither combines transactions into
one frame nor removes a sync. `IoSlice::advance_slices` advances only the bytes
reported by the kernel, including a result inside the header or payload; retrying
`Interrupted` does not advance. Zero is an error instead of an infinite loop.
Consuming the header also removes a trailing empty payload slice, consistent with
the existing empty-frame unit test. No new alias or unsafe-code requirement is
introduced in the production Rust.

Both append and checkpoint set journal poison before entering the write loop.
Their failure therefore reaches the same `Leadership::finish` fail-stop path as
before. The completed watermark only advances after successful `sync_data`.
Affected shard guards remain held through the before-publication hook, preserving
the distinction between durable publication and merely durable acknowledgement.
Frame writes can stop partway without making a transaction partly replayable:
recovery validates the full payload before decoding, and only a short final frame
is truncated. A complete checksum mismatch remains corruption.

Checkpoint retains its exclusion and replacement order: all shards held,
replacement file sync, same-directory rename, then directory sync. The error
after rename is deliberately ambiguous and poisons the live store; the recovery
path reopens and syncs the selected complete file. The separate directory lock
remains held through replacement and through each tested error.

## Scope

No blocking correctness defect was found in this change. This is a source review
and finite fault experiment, not a formal proof or physical power-cut test.
The shim returns an error at a selected syscall, or performs a genuine bounded
kernel write, and otherwise forwards calls. It does not evict the kernel cache,
simulate torn device sectors, alter flush ordering in a storage controller, or
explore all group-commit schedules. Existing queued-follower, process-kill,
complete-corruption and every-tail-cut tests are complementary evidence.

The performance conclusion remains for the complete-path benchmark. Removing
one common-path write syscall is not by itself proof of a throughput or tail
latency improvement.
