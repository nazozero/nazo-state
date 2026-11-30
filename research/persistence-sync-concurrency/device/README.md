# Issue 49: synchronization concurrency device gate

These controls evaluate filesystem behavior before selecting a WAL architecture.
They are not an engine implementation and do not establish crash recovery,
cross-shard transaction atomicity, a durable-prefix protocol, or physical
power-loss safety.

## Inherited evidence

The original #64 methods archive and nine-part results archive were decoded
directly from the retrieved issue comments and checked against their published
SHA-256 hashes. The archive hashes bind the public Issue #64 attachments linked below.
`../evidence/inherited-evidence-review.json` records exact independent pairwise
recomputation and input hashes. Compact original controls and all durable-panel
rows are retained in `../evidence/inherited-cnb64/`; `extraction.json` identifies
the original table and the exact row filter.

* Four callers, 4 KiB, `throughput` pass: median Nazo/Kevy throughput ratio
  **0.6523648985576841**, range **0.6288246639339959–0.6624298127910611**.
* CPU/op ratio: median **0.8920566986700597**.
* #64 filesystem control: four distinct files, one file per caller, 1,024
  appends per caller. A shared mutex around `write + fdatasync` is replaced by
  independent per-file mutexes. Parallel/serial throughput ratio at 4 KiB is
  **3.1149331852436535**, range **2.9062125580252105–3.785999729840815**.
* That control does not measure concurrent sync on the same inode. It is
  insufficient evidence by itself to choose either one WAL or partitioned WALs.
* Each run has 4,096 samples; #64 correctly leaves P99.9 unavailable.

Original sources:

* https://github.com/nazozero/nazo-state/issues/64
* https://github.com/nazozero/nazo-state/issues/64#issuecomment-7275085170
* https://github.com/nazozero/nazo-state/issues/64#issuecomment-7288023003

## New controls

| Mode | Files | Coordination |
|---|---|---|
| `same_serial` | One inode | A shared mutex covers full append and fdatasync. |
| `same_parallel` | One inode | A shared mutex covers the full append only; fdatasync calls may overlap. |
| `split_serial` | One file per worker | A shared mutex covers full append and fdatasync. |
| `split_parallel` | One file per worker | No inter-worker mutex; fdatasync calls may overlap. |

All workers independently **open** their descriptor, including the shared inode
modes; descriptors are not made with `dup`. Linux writeback-error cursors are
therefore not intentionally shared. This choice is only a device control and
does not implement the production engine's required error protocol.

Each worker has a pre-generated deterministic, unique record for each operation.
Each operation appends the whole record and waits for successful `fdatasync`.
Short writes fail the trial. Interrupted syscalls are retried. The output
`sync_calls` field counts completed sync operations; it is not an interposed
count of syscall attempts including retries. No failures are discarded.

File creation, initial file and directory synchronization, payload allocation,
and full byte/identity/per-worker-order verification are outside the timing
window. The measured interval begins at release of a worker barrier and ends
at the last worker's completion. Process CPU includes joining the threads;
the timing boundaries are kept identical across controls.

`timed=1` records append-plus-sync latency including mutex wait, and separately
the sum of fdatasync wall times. Sum sync wall / measured wall is mean sync calls
in flight; it is not a time percentage because calls can overlap. `timed=0`
omits per-operation clocks and latency bookkeeping. The two passes must not be
pooled. P99.9 is emitted only when a run has at least 100,000 samples.

RSS/PSS are process endpoints around the measured window. They include the
pre-generated payloads and latency arrays. Peak RSS is for the process lifetime,
including verification. These are diagnostic process memory measurements, not
engine memory measurements.

## Reproduce

Use a new data/output directory on the intended durable filesystem; do not use
tmpfs. Inspect its actual mount and select CPUs from the visible allowed set.
The runner keeps a deterministic shuffled plan, raw per-process receipts,
source/binary hashes, actual commands, UTC start/end times, environment details,
and each paired repetition. It holds the existing project experiment lock over
every full setup/measure/verify/cleanup process.

```sh
flock /tmp/nazo-state-round5-timing.lock gcc -O3 -std=c11 -Wall -Wextra -Werror -pthread sync_control.c -o sync_control
python run.py --out gate-1024 --cpus 0,1,2,3 --repetitions 5 --count 1024 --workers 1,4 --sizes 64,4096 --timed 1
```

Current observed data filesystem: `/workspace` on `/dev/vdb`, ext4,
`rw,nosuid,nodev,relatime`. `/tmp` is tmpfs and is used only for the coordination
lock, never for measured durable data. CPUs 0–8 are visible and permitted.
Detailed CPU topology and cgroup quota files are unavailable in this environment;
physical exclusivity, controller-cache behavior, and power-loss durability are
unknown. This is a different environment from #64's CNB overlay filesystem.
Results must retain their own environment identity.
