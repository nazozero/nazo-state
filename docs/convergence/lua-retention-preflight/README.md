# D: independent pre-execution retention study review

## Decision

The frozen Memory-only hot completion and idle-library comparison is suitable to execute after the one actual runner-schema integration failure below was corrected. This review does not assert a product build, product correctness run, performance benefit, final adoption, stable P99, allocator reduction, or durable-write benefit. The new Rust support source still requires its actual hosted build before any observations.

## Confirmed and corrected tool defect

The inherited lua_research.py always printed samples, commands_per_second, p99_us and cpu_ns_per_op. The new idle result intentionally has calls and snapshots instead. A real runner subprocess with a clearly marked schema-only Python stub reached cell 0, retained its raw row, then failed with KeyError('samples'); no complete.json appeared. This was not a product execution or performance sample.

The only runner edit adds a branch for workload fcall_retention_idle, requires schema pr158.lua-retention-idle.v1, and reports fill_calls and idle_snapshots. It retains the exact raw record and does not invent hot metrics. The old hot progress branch is unchanged. Wrong idle schema still preserves the failed row, records failure.json and stops without retry.

The original twelve lightweight protocol controls passed but did not execute this actual runner branch. The revised suite adds three real subprocess controls: idle shape accepted with no hot metrics; hot output and raw row unchanged; wrong idle schema fails after one row with no completion. All fifteen controls passed. git diff --check passed. The original failure and revised test logs are retained beside this review.

## Product and source scope

The protocol freezes parent 1f3b0a9b364a73c8e0af93e94f136ab02427d8b7 and candidate 2c9fce10fab9b58639c53729483a731b8a9a3239. Local production review used the corresponding fe20e24b delta in the running-retention worktree. Three changes retire stored-function RunDetails.command/name/admission after completion and make STATS recheck completion under the details mutex. Library.live, VM, user upvalues, native storage routing and effects are preserved. Cleanup executes before FCALL returns and is inside the measured request. EVAL avoids the additional cleanup lock. Atomic phase swap, invocation guard drop and surrounding native/WAL code are unchanged. Existing correctness receipts are inherited separately; this review does not replay them.

## Measurement contracts

The hot panel retains five public workloads on EmbeddedCommands and TCP, six balanced pairs, 1.5 seconds/minimum 1,000 commands, complete nanosecond histograms and separate TCP client/server CPU. Every reply and final value is validated. All ten A/A case gates must pass before hot A/B. The inherited throughput/CPU/P99 ranges are unchanged. P99 below 10,000 commands stays descriptive; count alone is not stability proof.

The independent idle panel loads sixteen distinct libraries and calls each once with its own 256 KiB binary pattern. Length and SHA-1 verify all bytes, and public FUNCTION LIST/STATS validate roster and completion before fill and after sampling. Temporary inputs/encoded requests/replies leave scope before the idle clock. No follow-up FCALL, forced GC, allocator trim or native command runs during snapshots. Original smaps_rollup, exact PID, capture offsets and complete process RSS/PSS are retained at scheduled 0/100/500 ms. Only predeclared 500 ms values govern the six-pair RSS/PSS median A/A gate for each path. Both paths must pass before idle A/B; the hot gate cannot calibrate idle or vice versa.

These are whole-process memory observations. The Lua VM, string pools, backing stack slots and general allocator may retain payload bytes after one host owner is dropped. The benchmark must not infer a literal 4 MiB allocation reduction, full payload release or the same gain for user-retained upvalues. TCP driver memory is separate; Embedded contains driver/validation state. Neither baseline subtraction nor allocator counters are claimed. No Write/Sync performance or new persistence guarantee is measured by this protocol.

## Build identity and failure handling

The common builder uses the same absolute source/target/driver paths, frozen commits, unchanged dependency lock, Rust 1.100.0, default capabilities plus sentinel/vector/timeseries/probabilistic and O3/LTO-off/debug0/CGU128. It records compiler invocations, actual artifact feature/profile/dependency signatures, runtime rlib identities, source hashes and immutable ELF hashes. Product tree feature defaults provide the other full capabilities at these exact revisions; actual feature records still require post-run audit.

Each cell gets a fresh process/server. One inherited runner lock serializes build and observations; A/A and A/B use frozen executables. Complete but failing A/A blocks only its own study. Invalid/partial evidence, execution failure or analysis exception stops the job and preserves raw output; no automatic rerun or relaxed threshold was added.

## Remaining pre-launch note

The new Rust support helper uses fields.len() % 2 != 0. This was flagged to root as a likely strict Clippy manual_is_multiple_of diagnostic, not as an observed compiler failure. An equivalent !fields.len().is_multiple_of(2) can be applied before source freezing. The reviewer did not edit the driver, workflow, protocol or production source.
