# Independent same-ELF synchronization diagnostic

This is separate from ranking. It executes real `write`, `writev`, `fdatasync`
and `fsync`, and preserves return values and `errno`. It neither skips nor
delays I/O. The 3-round default plan covers serial Nazo, explicit parallel Nazo
and official Kevy, with 4 callers/4 KiB and 1 caller/64 B: 18 processes.
All are common-stop `changing_write` throughput passes in the same ELF.

```sh
python3 research/parallel-batched/diag/diag.py --out /persistent/path/diagnostic
# After ranking binaries are frozen and the shared timing lock is available:
python3 research/parallel-batched/diag/diag.py --out /persistent/path/diagnostic --execute
```

Without `--execute`, this only records a plan. Execution builds the interposer
under the project lock, then holds that lock for each adjacent version block's
setup, measurement, full-byte live/reopen oracle, diagnostics and cleanup.
`--modes quiet,count` explicitly prepares 36 processes with an independent
paired probe-perturbation control. The default does not schedule that extra
control automatically. Neither mode enters the production ranking tables.

## Counting window and perturbation

The exact two process CPU values retained by the Rust client are matched to
two `P` snapshots. The first happens before the worker go barrier, the second
after all worker joins. The snapshots therefore read quiescent per-worker
counters. The interposer depends on this reviewed harness contract and rejects
additional process or thread CPU markers. It does not support arbitrary
background I/O or a different client merely because that client calls clocks.

Each worker's first/second `CLOCK_THREAD_CPUTIME_ID` call activates/deactivates
its own aligned slot. Preload and recovery occur on the main thread outside
those slots, so their initialization frames, directory syncs and recovered
frame reads are excluded. Per-operation counters are ordinary thread-owned
integers. Only allocating a worker slot uses a shared atomic, once per worker.
There is no per-operation shared counter or trace-file write. `P` snapshots
and the end-of-process trace incur their own diagnostic overhead.

The probe measures each real sync's wall time and counts both sync forms.
For each matched window it reports:

    q = real sync calls / actual completed operations
    L = sum of real sync wall / real sync calls
    O = sum of real sync wall / harness CPU-window wall
    same-window throughput = operations / harness CPU-window wall = O / (q L)

`L` and `O` have nanosecond/second units explicitly named in JSON. Concurrent
sync wall can overlap. This is time spent in the real synchronization call,
including guest scheduling, not physical media service time. The client's
service-window throughput and its distinct CPU-window throughput are retained
separately. CPU/op, worker CPU/op, RSS/PSS peak and endpoints come from the
instrumented client's actual output; raw memory samples stay in its receipt.

## Frame and batch validation

Only the Nazo controls enable frame parsing. Every successful full 20-byte
header must contain little-endian length and its complement. Payload bytes are
then tracked to completion per worker and file descriptor. The new 8-byte LSN
is inside the declared payload and requires no parser special case. A sync
records only complete pending frames written by that caller to that same file
descriptor, then resets that descriptor's count. This matches caller-driven
serial/parallel leaders, which write an entire ready batch and perform its sync.

Before accepting a diagnostic, the runner checks:

- Exactly two process snapshots and exactly the configured number of worker
  slots, whose CPU deltas reproduce the Rust worker CPU sum.
- Every worker's active interval lies inside the matched process snapshot times.
- No setup I/O in the initial snapshot and no I/O/parser errors.
- Nazo complete frames equal actual successful writes, weighted batches equal
  complete frames, and there are exactly two `write` calls per transaction.
- No partial payload or pending-unsynced frame at worker end.
- Kevy Always performs one real synchronization per successful write.
- `O/(q*L)` reproduces throughput from the same actual count and wall window.

The format checks are diagnostic assumptions about the current source, not a
generic WAL decoder. A future `writev`, split-header or background-writer path
must update and independently validate the parser; the runner currently fails
instead of reporting misleading batch sizes. The batch histogram retains bins
0..256; larger batches retain exact overflow frame and batch totals.

No call stacks or futex tracing are collected here. The residual worker wall
after subtracting non-overlapping per-thread write/sync calls includes request
generation, callbacks, coordinator waits, lock waits and off-CPU time. It does
not attribute that residual to any one component.

`plan.json` freezes exact order and inputs. `probe-build.json` binds source,
compiler command and `.so`; each process receipt retains ELF hash, command,
start/end, stdout and stderr. Raw trace `P/L/B/F/Z` records and `rows.jsonl`
allow independent recalculation. Filesystem and guest affinity are recorded;
the runner rejects tmpfs/ramfs WAL storage and never retries a failed ID.
