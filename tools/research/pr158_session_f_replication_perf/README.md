# F real replication suffix study — rebuilt research tools

This directory is a new implementation of an unexecuted research design. The
previous uncommitted tools became inaccessible after the execution environment
lost its scratch mount. These files are not a byte restoration of that work.
Only committed product source was recovered with native Git. No old archive,
encoded source, fragment or model-mediated repository transfer was used.

The frozen product pair is b266f875110e982443b9a03512973e52739253b2 →
03faf3de748948bbdf0a33b5de83edbedd969618. Existing candidate CI 48799332549
actually passed its seven named backlog tests in O0; its optimized/native-service
jobs were skipped. This study does not relabel old tests as execution of new
binaries and does not repeat completed product research.

## Frozen contract

`plan.json` fixes eight cases, six balanced same-ELF AA pairs and then six balanced
AB pairs. All 96 AA cells must finish and every gate must pass before any AB.
Case order rotates; every case has three A-first and three B-first pairs. No
retry, pair deletion, drift subtraction or threshold relaxation is permitted.

Both products retain full default service features and use Rust 1.100.0,
O3/LTO-off/debug0/CGU128. This is not the default ThinLTO profile. Each arm has a
separate initially empty Cargo target. Actual core/service features, profiles,
`fresh:false`, verbose core/lib/bin rustc commands, source maps, artifact hashes
and complete server ELFs are retained. There is one identical Rust client ELF.
Source checkouts and builds use native Git; builds and measurements are serial
under one nonblocking heavy lock on a dedicated CI runner.

All cases use one writer, 64 keys, 32-byte values, P16, and **32 P16 batches /
512 data commands per window**. Replicated cases use one real Nazo follower and
same-writer `WAIT 1 5000` after each window. At least 1,000 complete windows and
32,000 local P16 samples are required; Memory ≥5s, Sync ≥10s, each cell ≤600s,
and the build-and-collection watchdog is 18,000s. The execution step allows 330 minutes and its
hosted job 360 minutes, including setup, cleanup and final artifact retention.
An absolute budget failure stops and preserves its original partial evidence.

Every measured SET writes a new monotonic generation encoded as fixed 32-byte
ASCII decimal. GET expectations use the latest per-key generation. Preparation
cost is included in window time and client/total CPU. Local P16 RTT starts after
preparation. The rejected x/y draft returned to warmup state every 32 batches;
that could falsely pass reopening after losing all measured writes. Generations
prevent that blind spot. The Rust final model and independent Python replay of
the last 64 writes must agree with all primary/follower/reopen response bytes.
No extra post-timing sentinel write replaces measured-write durability evidence.

## Completion, observations and cost

Local replies, WAIT round trips and complete-window latencies have separate
histograms. At their minima, WAIT/window P99 has only about ten observations
above it. Those raw populations and P99 remain reported and gated conservatively,
without claiming stable extreme-tail evidence. Local P16 P99 cannot substitute
for end-to-end window P99.

Public INFO observation is part of the measured workload. The driver reads the
primary global offset after local replies, performs WAIT on the writer, and
observes the follower's applied offset. Global INFO may contain control frames
beyond the writer's last-write cursor, particularly in GET. A separate catch-up
poll after successful WAIT therefore has a 5s deadline and 1ms interval. This
is not mislabelled as a violation of WAIT's connection-local contract. All
observations, polls, byte counts and buffered receipt writes are included in
window time and CPU. No observation cost is subtracted.

Per complete window, data+WAIT+all INFO requests must be ≤128KiB and actual
global replication cursor advance must be ≤512KiB. Plain SET uses accepted
verbatim effect plus SELECT and MULTI/EXEC framing: conservatively 126B per
15-byte-key/32-byte-value SET, 64,512B for 512 writes plus GETACK. Actual offset
receipts remain mandatory; the source bound is not substituted for observation.
The product's 1MiB history, scheduling and persistence policy are unchanged.

Primary, follower, client and controller process CPU clocks are sampled separately;
service and total measured process CPU/data-command are reported. These clocks
include user and kernel execution for every thread of the four named processes;
they do not measure unattributed asynchronous work such as separate ksoftirqd
threads. Raw `/proc/stat` observations remain available. The CPU accounting
interval is slightly wider than the driver's measured seconds: it includes the
initial memory snapshot, barrier handling and other controller work between the
process-clock endpoints. Those costs are retained without subtraction. RSS/PSS
are recorded per process and in sums. Logical CPU assignments and physical
sibling groups are explicit; SMT sharing and cloud steal time are disclosed
rather than claiming exclusive physical hardware. The time and CPU intervals
include the observation traffic. All ordinary replies, histograms, counts,
offsets and final bytes are validated, without relabelling raw local-ACK
saturation as replicated throughput.

## Native state and lifecycle gates

Every cell starts fresh owned processes on port 0 with actual maxclients128.
Five simultaneous connections and two PING rounds verify capacity. Fixed Memory
priming is 32,768 changing writes to the same 64 keys in bounded windows. Replicated Memory requires
actual backlog size 1MiB, histlen within 128KiB of its limit, and first offset >1
with two consecutive stable-offset snapshots proving prefix eviction. At most
eight read-only INFO observations are allowed outside timing; no adaptive extra
priming is allowed. Sync uses 64 setup writes and reports its actual history.

ROLE/INFO shapes, addresses, online roster, offset ordering and both primary-side
and follower-side registered CLIENT identities are checked before and after
measurement. A reconnect invalidates a cell. User writes to a follower must fail
READONLY and leave no key. Fresh normal follower attachments are real, but this
protocol does not claim a captured PSYNC/FULLRESYNC wire header.

After strict Sync final-generation verification, original processes are killed
without graceful save. Both native directories reopen independently without
replicaof and must expose exactly the measured generations. This is
ACK-after-process-stop evidence, not physical power-loss proof or WAITAOF.
Successful private stores may be deleted only after full file hash inventories
and required reopen. Their WAL bytes are explicitly not included in artifacts;
all raw measurements, protocol files, logs, binaries and failures are retained.
Failed stores remain. Empty native lock-file transport omission does not count
as semantic evidence.

## AA quality gates

Six-pair median bounds: throughput/service/client/total CPU [0.95,1.05];
local/window and applicable WAIT P99 [0.85,1.15]. Every individual outlier remains.
The median-only counterexample [.1,.1,.1,1.9,1.9,1.9] has median 1. Consequently,
before execution, max/min of all six ratios was also frozen at ≤1.20 for
throughput/total CPU and ≤1.50 for local/window P99. Original median and additional
dispersion outcomes remain separate. Any required gate failure gives zero AB.
Passing this study does not itself establish Pareto adoption or A's final
integration/default-profile acceptance.

## Status

The original 180s/cell, 6,000s/study protocol remains recorded in
`execution-attempts.json`. Run 48815681613 failed before measurement while
parsing verbose Cargo stdout; its original AA0/AB0 evidence is retained. After
that narrowly scoped parser repair, run 48818523513 built both exact products,
completed 14 AA cells, then failed the 180s deadline in the fifteenth cell,
`AA-00-sync-replicated-set-B`, using the parent ELF. Its CSV contains only 696
complete windows (356,352 implied data commands), below the required 1,000.
After-barrier accounting, final-state and reopen verification did not complete;
that partial cell is not accepted. AB remained zero. Artifact 16542867501 and
native evidence commit `ebe64615f4a9e7548b76aa99475d03833c4f2ad2` preserve it.

The newly registered **600s/cell, 18,000s/study collection protocol** increases
sampling/watchdog resources only. It preserves the products, full feature/profile,
eight cases, writer/pipeline/key/value/window contract, sample minima, strict
Sync, identities, raw checks and every AA median/dispersion threshold. It starts
from zero: all 96 AA cells must be newly collected before any of the 96 AB cells.
No earlier 14 cells are spliced in, and the original failure is not rescored.
The possible complete panel is 192 new cells; any required gate still stops it.
This protocol has not run at its registration commit, which uses `[skip ci]`.

The newly implemented Rust driver and independent Python receipt checks have
separate saved milestones. Six actual standalone Rust helper controls passed
under Rust 1.100.0/O0, and nineteen Python synthetic controls passed.
Those are harness controls, not database tests or performance measurements.
Their original logs, including the initial Rust test compilation failure, are
retained under `driver-controls` and `controller-controls`.
Historical controls remain bound to their original source hashes. Only light
Python controls are run for this budget registration; CI must freshly compile
the changed driver and execute its six Rust controls before new measurement.

`run.py` now owns native process setup, fixed priming, CPU/memory accounting,
identity continuity, hard measurement deadlines, raw verification, Sync reopening
and the serial AA-before-AB schedule. The controller cuts off an unresponsive
measurement at its 600s deadline and preserves the failed cell; a late driver
result is not accepted. Four logical CPUs are required and the actual affinity
of each service and client is checked. Physical sibling groups are retained.

Only the final `[run f-repl-perf]` commit or an explicit manual workflow dispatch
runs the dedicated study. Actions retains the four actual frozen ELFs and all
observations for 90 days. A separate artifact-preservation job saves non-ELF raw
evidence and the ELF identities to the F evidence branch. It does not call an
ELF hash a permanent copy of that binary. The completed attempt history above
does not establish an accepted AA matrix, any AB result, or a speedup.
