# API-only adoption review

## Decision and exact inheritance

No implementation correctness blocker was found in the final API-only change.
The adoption unit is `Store::set_expiration`, its private commit hook, and
`DurableStore::set_expiration`. The C1/C2 clock, transaction and sweep changes are
not part of this unit; their experiments remain separate evidence.

Compared with F7 `ac8f72426d1563c524b933df5c50b9980f461033`, `git diff --numstat
ac8f724 -- src` contains only `57 0 src/store.rs` and `31 0 src/durable.rs`.
An independent `difflib.SequenceMatcher(..., autojunk=False)` check found only
three insertion blocks: 40 lines for the native API/hook, 17 lines for its failed
hook test, and 31 lines for the durable API. Removing these blocks from the
candidate bytes reproduces both F7 files **byte for byte**.

| File | F7 and restored SHA-256 | Reviewed API-only SHA-256 |
| --- | --- | --- |
| `src/store.rs` | `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9` | `3d13ca99fc29129b875f628bd339b02075389a9c5920913beb959d6d76055a31` |
| `src/durable.rs` | `c8b6599b0ef9a7fcc3e88e37b1888ab412e4ec213b18ba54095d438b148a4c83` | `c0903e0069c1342e9cd12eace59e5051f9d2274727f88f78adeef6737667186e` |

Every original method body, import, type and field is therefore unchanged.
In particular, this includes `Record::live/at`, prepared/ordinary reads,
`mutate`, `transact`, `sweep`, `note_expiry`, the shard/store layouts, durable
`change`/`transaction`, and `encode_operation`. The API introduces no timer
handle, per-record state, atomic field, clock call or branch into existing
operations. This establishes source-level inheritance, not identical executable
layout or a portable timing result.

## Native and durable semantics

The native hook hashes and finds the borrowed key under its shard write lock,
then tests the old record's liveness. A missing or already expired resident
returns false before the hook, without reviving an old incarnation. A live
record can receive a future deadline, cancellation (`None`), or an elapsed
deadline. The last case returns true for an applied change but makes the record
immediately invisible; a subsequent renewal or cancellation returns false.
Cancelling an already permanent live record also returns true.

Only the deadline field changes. The stored key/value remain borrowed, so this
path needs neither `Clone` nor replacement ownership, allocation of a timer, or
payload destruction. The existing conservative minimum is updated under the
same write lock as publication. Extension/cancellation may leave a stale early
bound and incur a later repair scan; this cost has not been eliminated. Sweep's
exact record check still prevents a stale bound from deleting a live replacement.

The durable wrapper preserves pre/post journal-health checks and the existing
clock-pair/deadline conversion rule. It logs a complete borrowed-key/value Put
for a live target deadline or no deadline, and Delete for an already elapsed
target deadline. This avoids the recovery dependency on an older, potentially
expired Put. Serialization and journal synchronization occur before the native
gate/deadline assignment. A hook error changes neither metadata nor owner.
The durable API still pays full value serialization, WAL bytes, and sync; native
owner preservation does not remove those persistence costs.

Admission is the protected old-record observation. If that old deadline passes
while serialization/sync is in progress, a successful admitted renewal or
cancellation can still publish, consistently with the existing update contract.
If the **new** deadline passes during that interval, publication preserves the
same elapsed absolute deadline; it does not restart its duration. Recovery also
sees an expired Put/Delete. These window cases follow from source ordering; the
current durable test suite does not deliberately stall inside that exact window.

## Final validation plan

The proposed native five tests, durable eight tests (plus the subprocess helper),
failed-hook unit test, and complete normal CI are appropriate for this unit.
They cover non-Clone identity/address/Drop behavior, shortening/extension/cancel,
past deadlines, absent/expired no-ops, contention with sweep, replacement
incarnations, lock admission, serialization rollback, failed journal rejection,
reopening after the original deadline, and acknowledged state after process
kill. Final test receipts must identify the API-only source, rather than reuse a
C1/C2 receipt. This review did not rerun tests or performance measurements.

The final 108-run public-API campaign (three engines, two payload sizes, three
workloads, two measurement phases, three repetitions) should also bind the final
source and actual ELF.
F7 and the candidate both pay caller `Instant::now()` for relative TTL; Kevy
uses its public relative-TTL API. Cancellation/rearming is timed as two calls
and its latency remains the complete cycle. All engines begin cancellation
with a finite deadline, so Kevy's different already-permanent `persist` return
value is outside this trace. The oracle checks every payload byte, return count,
residency and live-finite TTL class/range. Separate correctness checks shorten
to 60 seconds, renew to one hour, and inspect cancellation's intermediate
permanent state. The campaign does not assert identical per-call absolute
deadlines across independent clocks or measure durable sync performance.

The added `ttl-query` workload uses the same old `update(Change::Keep)` wrapper
for F7 and the candidate, including its write-lock acquisition, internal
liveness clock and callback remaining-time clock; Kevy uses public `ttl_ms`.
Whole milliseconds are computed and their live-finite range is checked inside
the timed action. The directed correctness test covers shortened/extended,
permanent (`-1`) and absent (`-2`) query results. This is a remaining-time query,
not merely a value read with a TTL check, and it introduces no production API.

Replaying the rejected 348-run C2 matrix is unnecessary for these unchanged old
paths. No additional test or timing matrix is requested by this review. The
source-level no-added-work statement must remain distinct from a universal
no-regression timing claim.

The author's `audit/api-only-tests.log` was inspected: both debug and release
all-feature suites show the five native and eight durable tests passing, with
the subprocess helper ignored as an independent test. The interrupted disk-full
build is retained separately and is not a benchmark sample. The final new
durable doc comment now correctly distinguishes complete Put from elapsed
Delete; the byte-restoration proof and hashes above were rechecked after that
comment change.
