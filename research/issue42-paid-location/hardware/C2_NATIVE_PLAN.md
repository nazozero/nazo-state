# C2 native complete-path plan

This is a new same-build experiment, after C1 and the user's objective correction.
The implementations are Baseline, strengthened Box/Arena, direct-native four-slot
H4, and logical hash-grouped native Swiss at target 16, 64 and 256 residents.
All seven use the same deterministic DefaultHasher, exact u64 keys/scalars,
16 shard guards, current-key TTL and native operation contract.

Throughput: 4,096 and 65,536 keys; read, miss, live-TTL read, renewal, remove/insert
cycle, two-key atomic transaction, and expire/sweep/reinsert cycle. Three complete
shuffled repeats: **294 rows**. Ordinary/mutation traces have 1,000,000 measured
operations after 10,000 warmup operations. Sparse expiry has 5,000 complete cycles
after 100 warmup cycles. All operation units and counts remain distinct.

Tails: same seven implementations and operations at 65,536 keys, three repeats:
**147 rows**. Every run, including sparse expiry, has 100,000 measured operations
to admit P99.9. Use `--latency --ops 100000 --sweep-ops 100000`; no timer subtraction
and no per-op timestamps in the separate throughput pass. These are closed-loop
operation durations, not a service-arrival process. No repeats are pooled.

Initialization inserts key+1 at each key. After timing, every key/value is
validated. A separate untimed replay derives two-key transaction results using
wrapping arithmetic and the exact warmup/measured RNG sequence; the global sum
alone is insufficient. Every cycle returns the key/value set to its required
state. Baseline renewal necessarily uses scalar-copy update because it has no
TTL-only API; that row does not establish a non-Clone payload renewal comparison.

`CLOCK_PROCESS_CPUTIME_ID` brackets the actual phase. RSS/PSS and procfs CPU are
separate endpoints outside the loop; whole-process wait4 includes setup/teardown.
Inspect the actual linked ELF before timing. Root src, all four research native
crates, shared lifecycle/journal, runner and binary are bound. All raw per-run
aggregates and regressions are retained. #35 physical/PMU admission remains
blocked. No instruction, cache-traffic or stable universal ranking is imputed.
