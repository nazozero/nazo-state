# 22001: preregistered narrow gather-write control

Base: 1be418ac11b1df90e8291968b74f0a56ea16e70f. Issue #94.
Only production change: journal frame header/payload write loop. No concatenation,
new allocation, format, ticket, lock, publication, synchronization or Memory path.
Existing public-API reliability_probe and Cargo.lock are byte-for-byte inherited.

Correctness first: all library/workspace tests; exhaustive partial positions in
empty/nonempty frames; Interrupted retry; WriteZero, WouldBlock, StorageFull and
other failures; inherited Linux Write, dynamic multi-key, directory, service
admission and ACK/recovery fault controls. Fault-only writev adapters force legal
first-iovec short writes so existing syscall injection cannot silently disappear.
They do not certify the kernel/device. Uninstrumented and strace runs are separate.

Performance: 6 balanced pairs per 64B/4KiB, 1/4 callers, Write/Sync, throughput
and latency (separate processes). Same baseline/candidate ELF pair on each host.
Write 131072 operations; Sync 4096. Fixed random seeds and 1024-key public API work.
Actual worker CPU affinity explicitly sets 1 or 4 CPUs. No sample exclusions.
Allocation controls: 2 pairs/cell. Memory mixed20: 6 pairs/cell.
Maintenance: 6 pairs of 4 x 4096 mixed20 operations, barriers and checkpoints included.
Every persistent process checks all 1024 final values after normal reopen.
P99.9 needs >=100000 samples per process; otherwise raw retained but unqualified.
No throughput comparisons between timed and untimed processes. Pair ratios are
computed before their median; absolute metric medians are shown independently.
Compare complete work CPU, RSS/PSS, tails, alloc, barriers, checkpoint, WAL size,
drop and reopen. These short controls do not establish long-term bounds or power-loss.

Adoption requires correct contracts and clear complete-path benefit without a
stable material regression. Fewer syscalls alone do not grant adoption. No full
#93 repetition, no new backend or synchronization mechanism, no main merge.
