# Final core correctness and lint gates

All six requested commands completed successfully under exact Rust 1.100.0
(`0ef1bc386059596dada8fb65b50425aab2ea637a`). Each command acquired and released
the existing `/tmp/nazo-state-round5-timing.lock` separately; the batch did not
retain the lock between commands. No benchmark was run.

| Gate | Result | Evidence |
| --- | --- | --- |
| `cargo fmt --all` | Exit 0; no file changed | [Receipt](fmt.json), [output](fmt.log) |
| `cargo fmt --all --check` | Exit 0 | [Receipt](fmt-check.json), [output](fmt-check.log) |
| `cargo test --locked --offline --all-features` | 90 ordinary + 3 doctests passed; 4 subprocess entries ignored | [Receipt](debug-all.json), [output](debug-all.log) |
| Same test command with `--release` | 90 ordinary + 3 doctests passed; 4 subprocess entries ignored | [Receipt](release-all.json), [output](release-all.log) |
| `cargo test --locked --offline --no-default-features` | 47 ordinary + 3 doctests passed; 0 ignored | [Receipt](no-default.json), [output](no-default.log) |
| `cargo clippy --locked --offline --all-features --all-targets -- -D warnings` | Exit 0; no warnings | [Receipt](clippy.json), [output](clippy.log) |

The four all-feature ignored entries are:

- `commit::tests::crash_group_writer`;
- `journal::tests::crash_writer_subprocess`;
- `tests/crash.rs::crash_writer`;
- `tests/ttl_durable.rs::deadline_ack_writer`.

They are subprocess entrypoints used by ordinary process-kill tests and are not
counted as four additional ordinary passes. Existing process-kill tests are
still process-crash evidence, not physical-power-loss certification.

The new `held_read_many_admits_ordinary_reads_and_preserves_native_retirement`
and `shared_multi_key_reads_recheck_health_after_the_callback` both passed in
debug and release. The first also has a separately executed, intentionally
failing [exclusive-admission negative control](../negative-exclusive/README.md).
The new independent-history test and its fabricated-fracture negative model
are included in both all-feature runs and the no-default run.

The input SHA-256 maps before and after all six commands are identical. No
production semantic fix or formatting change was made by these gates. Every
log hash and receipt was checked again in [AUDIT.json](AUDIT.json).

- `src/store.rs`: `3694051041dfdd080f3b21e5f242191540d0c1e1a7824ae372073287f997320d`
- `src/durable.rs`: `9ff47345b15591eb453e9e4149c98d9bc990dbff2cd2b54b0cbd36fd5cd0fbc8`

The [executed runner](run_gates.py) records command arguments, environment,
source maps, compiler, queue/acquisition/execution times, exit code, watchdog
status and per-binary test counts. [summary.json](summary.json) preserves the
individual suites rather than just the summed pass count. All six exited zero,
all watchdog flags are false, and no failed gate was replaced or retried.
