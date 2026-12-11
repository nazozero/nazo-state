# Exact borrowed-argument correctness protocol

Prepared by session D on 2026-12-11. The first execution failed an actual parent
assertion; see `research/pr158-session-d-borrowed/oracle-revision-20261211.md`.
This revised workflow and helper define the next gate, not a passing result.

## Frozen comparison and execution order

The common public parent is published commit
`c626b99265f885f7b102d467f12f667b49a18876`, tree-equivalent to local `cdc11cf4`.
The candidate is the invoking workflow's complete `github.sha`, checked against
the candidate checkout. Parent source is an independent worktree created from
the already fetched and verified object database. The helper does not rewrite
either source tree or modify the root workspace membership.

One Linux Actions runner executes these stages sequentially:

1. Parent: build only the full-capability server `lua_runtime` integration
   executable at O0, then run each of the two common tests separately.
2. Candidate: repeat the same build and the same two exact test names at O0.
3. Candidate original runtime: use the proven `lua_runtime_oracle.toml.in`
   mini-workspace and its unchanged lock, build the actual runtime `src/lib.rs`
   as a release test executable at O3, then run each original string-view test
   separately. Only `coroutine,debug` are enabled, with default features off.

The original template/lock come from the earlier successful bounded-dump
protocol. This workflow does not execute bounded-dump tests. They can be
compiled into the runtime lib test executable but are never selected here.
The root's excluded runtime crate is not silently counted as covered by the
service build.

The helper freezes the full service test file to SHA-256
`58c1e73b45dda3f77401174754e42d87a169861b7a3e6d40d97976e78d1fa808`
in both arms. It freezes the original private test module to
`68fe9c8652e6db93e1db3b73509364be318901cb9e33f6c020e18b2b8be017e7`.
The two public and three private names are literal constants in the helper.
An oracle edit requires an explicit new protocol, not broadening a substring
filter after observing results.

## Actual execution and evidence requirements

Cargo build and test execution are separate. Cargo runs with `--no-run` and
`--message-format=json-render-diagnostics`; actual compiler artifacts are saved.
The helper requires exactly one appropriate test executable, the declared O0
or O3 opt level and debug-assertion mode, all declared service features, and
actual `coroutine,debug` features for both omnilua and lua-stdlib. It also saves
Cargo metadata and independently checks that the mini-lock's registry packages
are exact product-lock identities. All Cargo JSON remains available, including
host/build artifacts, rather than labeling every dependency with one profile.

Each test runs its built ELF directly with `--exact --nocapture
--test-threads=1 --color=never`. Passing requires exit 0, exactly the expected
named `ok` line, a one-passed/zero-failed/zero-ignored libtest summary, and an
unchanged executable SHA-256. A filtered-out test, compile failure, signal,
timeout, unexpected name or unrelated successful test cannot satisfy the gate.
Both tests in a built stage are observed before ordinary assertion failures
make that stage fail; a failed stage stops later stages without replacing it.

Service profiles are O0/debug 1/LTO off/CGU128 with debug assertions enabled.
The runtime private profile is O3/debug 0/LTO off/CGU128 with debug assertions
disabled. Actual Cargo artifact profiles are retained; this is correctness
evidence and makes no throughput or memory-performance claim.

Each command records arguments, working directory, timestamps, exit/timeout
status, raw stdout/stderr and their hashes. Builds have a 1,800-second deadline;
each test has a 180-second deadline. Owned process groups are terminated on
timeout or interruption. The workflow has an independent 40-minute limit;
a forced runner kill is not reported as a completed cleanup or passing test.

Source snapshots preserve all Lua crate Rust source, their manifests, the root
manifest/lock, the service script tree and common test source. Hashes are
rechecked after a successful stage. Every stage records its exact test artifact
and binary hash. Targets and binaries are private temporary build outputs and
are not uploaded; all source, commands, build JSON, attempted test output and
receipts are uploaded even on failure. The top-level inventory hashes the
retained evidence. Fetch failures remain in the separately retained fetch log.

## Scope

Expected success is four public executions (two names in each arm) and three
candidate runtime executions. The public tests use Embedded Memory. TCP,
Write/Sync recovery, broad runtime conformance and performance remain separate
work; none is inferred from these seven targeted test executions.
