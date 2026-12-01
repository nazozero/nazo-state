# Parallel durability fault schedules

This Linux-only controller runs the dedicated ignored `parallel_fault_actor`
entry in the actual `parallel_durability` test executable. It calls real file
I/O through an LD_PRELOAD interposer and controls selected return boundaries.
It is a correctness study, not a performance or physical power-loss test.

The completed S3/S4 results, compiler identities, frozen actor hashes and
precise guarantees are in
[FINAL_CORRECTNESS.zh_CN.md](../parallel-batched/FINAL_CORRECTNESS.zh_CN.md).

Build the test executable with the selected candidate and Rust 1.100.0.
Use Cargo's `compiler-artifact` JSON to identify the `parallel_durability`
executable, then retain its exact bytes and hash before another build changes
the target directory. The completed run's archives already include frozen
actors and their original artifact receipts.

```sh
cargo +1.100.0 test --locked --all-features --no-run --message-format=json
python3 research/parallel-faults/run.py \
  --binary /absolute/path/to/parallel_durability-test-executable \
  --out /persistent/results/faults-new-attempt \
  --modes reverse,error-race,write-short,write-eintr,write-zero,write-eio,sync-eio
```

The output must be new. The controller compiles the interposer, records the
actual compiler command, binds actor/source/shared-library hashes, and keeps
each mode's stdout, receipts, markers and small recovery image. It does not
retry or replace a failed attempt. Compilation and execution hold the project
timing lock by default; `--lock` can select the shared finalization lock only
after performance measurements are over.

S3's `reverse` and `error-race` use two independent callers. Do not run those
controller schedules on S4: its intentional singleton admission gate would
wait for the held first I/O. S4's separate branch/patch adds
`s4-singleton-release,s4-singleton-error,s4-batch-reverse,s4-batch-error` plus
the five write/sync fault modes. Its witnessed B-only waiting and B+C batch
completion are distinct properties. See the retained
[S4 patch](../parallel-batched/patches/s4-admission.patch) and its included
`S4_SCHEDULES.zh_CN.md`.

All acknowledged values are checked in full after reopen. A synthetic error
after a real successful sync may leave the entire failed transaction
recoverable; an error is not a promise to roll back. No acknowledged
transaction may disappear, and a transaction may never recover partially.
