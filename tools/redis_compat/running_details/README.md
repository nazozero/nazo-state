# Session D: completed FCALL host-detail lifetime

Frozen parent: `1f3b0a9b364a73c8e0af93e94f136ab02427d8b7` (bounded bootstrap
source/owner candidate). The production change is commit
`fe20e24b04b1c6467472cdaf5530f530286eec94`; tests and control tooling are
separate commits. This is a correctness and ownership candidate. No throughput,
CPU, P99, process RSS, allocator return-to-OS or benchmark result is claimed.

## Production boundary

`track` makes a Rust-owned copy of every FCALL argument for FUNCTION STATS.
The function directory retains each library's VM, including `RunDetails`,
between calls. Previously, completion marked phase 3 but kept that command,
name and ScriptHandle until the same library was invoked again or dropped.

After the existing `drop(ScriptRun)` and the original `phase.swap(3, AcqRel)`,
only FCALL/FCALL_RO now retire those three host owners. The buffers are dropped
outside the details mutex. EVAL's completion path acquires no additional lock.
The kill/first-write CAS, old phase returned by the final swap, VM, library
directory, Lua upvalues and native publication/WAL paths remain unchanged.

FUNCTION STATS rechecks phase after acquiring the details mutex, before writing
any response bytes. A reader therefore serializes a complete live snapshot or
skips the completed invocation. No inverse details-to-active lock is added.

Public admission already drains admitted activities in `ScriptRun::drop`.
The deterministic race test intentionally calls the local STATS operation
directly, so that this outer drain cannot hide a missing lock-local recheck.
It does not claim an observed public-socket failure in the frozen parent.

## Frozen oracles

The new multi-library test runs real FUNCTION LOAD and FCALL bodies through
the ordinary script entry, client barrier and native Memory command scope.
Two cached libraries remain strongly held. Payloads of 65,543 and 131,089 bytes
include the full byte range. Both RESP2 and RESP3 verify exact returned bytes,
empty retired command/name capacities, absent admission, unchanged library/VM
identity and continuing Lua counters. A later ordinary Lua error changes a
captured value once, releases host details, and a subsequent FCALL_RO returns
that value with the expected counter. No script is rerun to recover its keys.

The STATS test first checks a complete active command including binary KEYS
and ARGV. Its one-shot thread-local test hook pauses a reader after the first
phase check but before the details lock. Completion retires the data, then
channel disconnection releases the reader. The response must be absent, never
an empty running command. Disconnection also releases the reader during a
controller unwind; the watchdog and runner deadline are failure conditions.

The runner reuses these existing libtest gates without changing their source:

- `script::vm::busy_tests::busy_scripts_let_watch_observe_only_later_mutations_and_remain_killable`
- `embedded::patch_tests::list_script_and_exec_commit_bounded_redo_without_losing_later_changes`
- `embedded::native_persistence_tests::lua_network_propagation_flags_never_suppress_native_wal_recovery`

These exercise the existing shared KILL/WATCH ordering and native error-prefix
and WAL recovery contracts. The new private tests are not a replacement for
the full candidate CI or the existing real-socket `lua_busy.py` FCALL
STATS/KILL contract before integration. No extra implementation-specific KILL
or persistence mechanism is introduced here.

## Two production-only counterfactuals

`retain_completed_details.patch` removes only the host-detail release body.
The same multi-library oracle must fail at its declared retained-owner
assertion. `skip_stats_recheck.patch` removes only the second phase check;
the same scheduled STATS oracle must fail at its declared retired-snapshot
assertion. Both leave all test source, hooks, final swap and native operations
identical. They are applied independently and reversed before proceeding.

`protocol.json` pins candidate source hashes, unchanged test/gate hashes,
patch hashes, post-patch source hashes, exact test names, panic lines and
assertion markers. A compilation error, zero tests, timeout, signal exit,
watchdog failure or unrelated panic is invalid evidence. Each intended
negative must successfully compile and execute exactly one failed libtest.

## Isolated execution

The workflow has one Ubuntu 24.04 job, Rust/Cargo 1.100.0, Python 3.12 and a
25-minute deadline. It passes the actual full checkout SHA to the runner and
uses that same local object database for the private worktree, including a
depth-1 checkout. The runner obtains an exclusive runner-temp lease and runs
all builds and exact tests sequentially with fixed source/target paths. It
uses an explicit O0 functional test profile, all server features and an ELF
hash before/after each execution. Test listing and each nonzero exact result
are recorded. Source-manifest validation runs on the complete remote tree.

All raw command logs, compiler JSON, complete test output, source diffs,
identities, failure reports and hashes are uploaded even when the job fails.
No benchmark runs in this workflow. Local preparation uses a sparse checkout;
only absent files actually marked skip-worktree and unchanged in the index
retain their baseline manifest entries. Ordinary deleted files are not kept.

Source preparation was limited to reading, Rust parsing/formatting, Python AST
and protocol/diff inspection. No local compile, service, test, benchmark, push
or PR comment was performed.
