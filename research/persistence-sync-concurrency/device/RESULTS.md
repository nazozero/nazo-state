# Device gate result: retain the single-WAL option

## Finding

In this environment, allowing synchronous appends to overlap `fdatasync` on the
**same inode** increased throughput in all five paired four-worker repetitions,
for both 64 B and 4 KiB records. A partitioned WAL is therefore not a necessary
precondition for investigating sync concurrency.

This is a filesystem control, not an engine improvement. Every control operation
has its own successful fdatasync; the existing engine's group commit already
reduces sync calls per operation. The control ratios cannot be projected directly
onto that engine, and this gate does not select or validate a production protocol.

## Complete paired results

Five repetitions per cell; all ratios below are the median of **per-repetition
ratios**. The four-worker trials have 4,096 records each. P95/P99 are measured
append-plus-sync wall latencies including control-mutex wait. P99.9 is unavailable
because no individual run reaches 100,000 samples.

| Four workers | Throughput ratio [min, max] | Faster repetitions | CPU/op ratio | P95 ratio | P99 ratio |
|---|---|---:|---:|---:|---:|
| 64 B, same inode parallel / serial | 2.296698 [1.645283, 2.548470] | 5/5 | 0.898662 | 1.880701 | 0.828003 |
| 4 KiB, same inode parallel / serial | 2.303403 [1.902282, 2.983172] | 5/5 | 0.815248 | 1.665164 | 0.611274 |
| 64 B, distinct files parallel / serial | 3.036030 [2.439893, 4.073416] | 5/5 | 0.496383 | 1.194291 | 0.115729 |
| 4 KiB, distinct files parallel / serial | 2.638165 [1.484818, 2.934687] | 5/5 | 0.748508 | 1.493917 | 0.747971 |
| 64 B, distinct files parallel / same inode parallel | 1.249735 [1.211910, 1.519260] | 5/5 | 0.570019 | 0.700909 | 0.624657 |
| 4 KiB, distinct files parallel / same inode parallel | 0.944061 [0.585000, 1.333404] | 2/5 | 0.892542 | 1.157894 | 1.399287 |

For four workers at 4 KiB, same-inode serial and parallel throughput medians are
963.897 and 2,433.911 operations/s. Their medians of mean sync calls in flight
are 0.956123 and 3.529050. Distinct-file serial and parallel throughput medians
are 926.757 and 2,343.637 operations/s. These column medians are descriptive;
dividing them is not the paired estimator above.

The same-inode parallel P95 is **worse in all five repetitions** at both sizes.
At 4 KiB, P99 improves in four of five and CPU/op improves in four of five.
Attributing the shape to mutex scheduling would require additional instrumentation;
it is not established as a root cause here. The measurements do not support a
blanket claim of improved tail latency.

Single-worker comparisons are negative controls because there is no concurrent
sync to exploit. Same-inode parallel/serial throughput is 1.018474
[0.790803, 1.375900] for 64 B and 0.828548 [0.784232, 1.129871] for 4 KiB.
Distinct-file parallel/serial is 0.746533 [0.679861, 1.185726] for 64 B and
0.975020 [0.812144, 1.283603] for 4 KiB. This scatter is retained, and it limits
the precision of small-effect conclusions. No single-worker advantage is claimed.

## Identity and verification

* 80/80 planned processes completed; no failed IDs, reruns, or omitted records.
* All 204,800 appended records passed full-byte, unique identity, per-worker
  order, final file length, and complete-count verification.
* `../evidence/device-gate/audit.json` rechecks matrix completeness, record counts, the exact
  source and executable hashes, and paired CPU, RSS/PSS, P95/P99 and throughput.
* `../evidence/device-gate/*.json`, `rows.jsonl`, `rows.csv`, `pairs.json`, `plan.json` and
  `environment.json` preserve every command, result and environment receipt.
* `sync_control.c` compiled with `gcc -O3 -std=c11 -Wall -Wextra -Werror -pthread`.
* All measured data lives under `/workspace` on `/dev/vdb`, ext4,
  `rw,nosuid,nodev,relatime`. `/tmp` is tmpfs and only contains the shared lock.
* Workers are pinned to visible allowed CPUs 0,1,2,3. Topology, physical
  exclusivity, hidden cgroup restrictions and controller cache guarantees remain
  unknown. This environment is not the earlier CNB overlay filesystem.

RSS/PSS are this diagnostic process's endpoints including pre-generated payload
and latency arrays. They are not engine RSS/PSS. Process-crash recovery, injected
I/O errors and physical power loss are not exercised by this control.

## Next implementation boundary

The evidence supports trying the smallest single-WAL protocol that permits
append progress and overlapping durable flushes, while preserving opportunistic
group commit and the single-worker fast path. It does not justify sharding the
WAL before comparing that smaller option. Whichever design is tried must prove
its durable-prefix accounting, independent error observation, panic/fail-stop
behavior, checkpoint exclusion and replay ordering, then pass the full engine
matrix including mixed transactions and failure recovery.
