# Actual exclusive-admission negative control

**The selected release test failed at the intended ordinary-reader progress
assertion, and exited without hitting its process watchdog.** It was executed
once; no failure was replaced or retried.

The isolated copy contains only Cargo.toml/Cargo.lock, src and the native
read-many test. Its sole source mutation changes
`Store::read_many`'s `self.shards[id].0.read()` to `.write()`. This leaves query
hashing, routing, sorting, lookup, TTL observation, callback and retirement
behavior intact while removing shared admission. The full method's shape is
preserved; no write mode was added to the production API.

| Observed item | Result |
| --- | --- |
| Compiler | Rust 1.100.0, `0ef1bc386059596dada8fb65b50425aab2ea637a` |
| Profile | Release, optimized with debuginfo |
| Selected test | `held_read_many_admits_ordinary_reads_and_preserves_native_retirement` |
| Cargo exit | 101, expected failed test |
| Test duration reported by libtest | 2.04 seconds |
| Complete build plus test duration | 8.447941257 seconds |
| 60-second process-group watchdog | Not triggered |
| Failure | `tests/read_many.rs:275`, `read_progress.unwrap()` returned Timeout |
| Mutation | One shared-to-exclusive guard acquisition hunk |

The gate was released and the borrower, ordinary reader and writer were all
joined before the assertion. This validates that the test can detect exclusive
admission without deadlocking on its deliberately blocked reader. The final
owning-remove part of the test follows the failed assertion and therefore does
not execute in this negative variant; its positive correctness evidence belongs
to the author's shared-source test runs.

The existing `/tmp/nazo-state-round5-timing.lock` was held continuously for
compilation and execution. Lock acquisition was at 2026-11-30 11:01:32
Asia/Shanghai, and all child execution completed by 11:01:41. The earlier wait
for the common lock is recorded separately and is not test time. The lock was
not replaced or bypassed. A shared flock is coordination, not evidence of
physical machine exclusivity.

## Evidence

- [Command, environment, compiler, source hashes, timing and actual exit](receipt.json)
- [Complete cargo/libtest output](output.log)
- [Only source mutation](mutation.patch)
- [Original store source](store.rs.before) and [mutated source](store.rs.after)
- [Independent result, assertion-line and ELF-hash verification](OUTCOME_REVIEW.json)
- [Executed preparation/runner script](run_negative.py)

No benchmark was run. This control isolates the shared-admission property; it
does not attribute a throughput or percentile gain to lock mode, and it does
not prove reader or writer starvation freedom.
