# Independent durability fault and crash controls

The public-API helper is `tests/concurrent_durability.rs`. It makes no changes to
the native memory engine. Its ordinary test starts four callers, records complete
external START/ACK lines, kills the writer with SIGKILL, drains every remaining
complete line, and reopens. It covers 64 B and 4 KiB values, with and without
competing checkpoints.

Each four-key transaction updates two ordinary keys and adds two unique witness
keys. Recovery checks every ACK, both complete witness payloads, missing/forked
dependencies, cycles in the combined transaction graph, and all final values.
IDs are allocated before lock acquisition and are never mistaken for commit
order. Concurrent in-flight calls are counted per writer; the serial `ACK+1`
bound is not reused. Recheckpoint/reopen and a subsequent durable write also run.

The Linux interposer runs thirteen finite schedules. It verifies reversed sync
completion and a delayed synthetic EIO, short writes, EINTR, zero-progress writes,
partial write followed by EIO, sync EIO, and checkpoint write/sync/rename/directory
sync failures, plus sync-handle duplication failure during open and after
checkpoint replacement. Errors must fail closed across every public durable API and the
resulting journal must reopen according to the uncertain-error contract.

The delayed-EIO schedule intentionally performs A's real fdatasync successfully
before holding its return. B can finish a real fdatasync and return from the
syscall while A's result remains unclassified. No epoch member may ACK during
that interval. Releasing A produces a synthetic EIO. Both calls must then fail,
and all APIs must observe fail-stop. This is a concrete concurrency/failure
protocol test; it is **not** an actual injected kernel writeback error or media
corruption experiment. Both errored operations are expected to survive recovery
because their real sync calls succeeded before the synthetic error.

The concurrent helper identifies a second unlocked shard through public API
observation before arming faults. It does not assume that two chosen keys hash
to different shards.

Build the exact candidate with Rust 1.100.0, retaining the emitted ELF path:

```sh
cargo +1.100.0 test --locked --all-features --test concurrent_durability --no-run --message-format=json
```

Run the ordinary crash test under the cooperative benchmark lock, then run the
fault controller against the already-built helper (do not preload any benchmark):

```sh
PATH_TO_TEST_ELF --exact concurrent_acknowledgements_preserve_atomic_witnesses_and_dependencies --nocapture
python3 research/persistence-sync-concurrency/faults/run.py --executable PATH_TO_TEST_ELF --output NEW_RECEIPT_DIRECTORY
```

`validate.py --output NEW_DIRECTORY` builds the exact candidate, runs all five
crash cohorts (ACK triggers 3/17 for 64 B and 257 for 4 KiB), rechecks full raw
START/ACK ledgers and recovered snapshots in independent Python, runs the fault
cases, and builds a separate generated early-ACK negative source. Its only
production difference removes the `active == 0` completion guard. The negative
must be rejected specifically by the early-ACK oracle. Pass
`--helper-source-root NEGATIVE_CHECKOUT` when invoking `run.py` directly against
that negative ELF; controller and compiled-source identities are recorded separately.

The runner refuses to overwrite an output directory and preserves each original
failure, log, command and source/ELF hash. Fixing a harness defect requires a new
receipt directory; do not replace failed results. The helper's two ignored tests
are subprocess entrypoints, not silently counted as ordinary passing tests.
After all processes terminate, `compact.py` archives generated negative sources
and fault WALs, compresses complete recovery snapshots, verifies their bytes,
and removes only its own reproducible build intermediates and controller files.
`RETENTION.json` records retention/removal without rewriting original receipts.
`verify_crash.py` reads raw or compressed snapshots for offline rechecking.

SIGKILL preserves OS caches. These tests do not certify physical power loss,
controller-cache correctness or equivalence across all filesystems. Existing
frame corruption, typed-decode, TTL, ownership and directory-retry tests remain
required; this suite adds the concurrency boundaries they did not exercise.
