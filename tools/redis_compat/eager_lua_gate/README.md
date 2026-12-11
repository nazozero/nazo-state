# Exact eager Lua capability gates

This is a serial correctness workflow for session D's pure eager Lua feature
composition. It never starts a performance experiment. The parent source is
the published `1267f6822fb2c9bfd1eaec2fa6718b7966be413a`; candidate identity is
the actual triggering `github.sha`.

## Frozen execution contract

The runner first checks the source manifest, saves the checkout commit/tree,
and compares protected source against the actual fetched eager reference.
`work.rs`, `work_tests.rs` and `admission.rs` must be byte-identical. Removing
only the four added Lua attributes from reactor must produce its eager parent;
follower permits only the two Lua attributes and neutral `script_entry`
forwarding. Ported source hashes must match the source-composition receipt.

Both configurations use Cargo/Rust 1.100.0 and O0 correctness profiles:
debug=1, debug assertions and overflow checks enabled, LTO off, codegen units
128, incremental off and two compiler jobs. The environment is cleared of
inherited profile/flags/wrapper overrides. Actual Cargo compiler-artifact
features and profiles are checked, and verbose rustc commands must contain the
explicit warning/LTO/codegen flags. This is not a default ThinLTO or performance
acceptance run. Host build scripts retain Cargo's own build-override profile;
they are recorded but do not substitute for runtime library/test artifacts.

1. **No Lua:** `--no-default-features --features sentinel,vector,timeseries,probabilistic`.
   The normal dependency tree and actual compiler artifacts must omit all
   nine Lua packages. The ordinary library, binary and selected test targets
   first run Clippy with `-D warnings`. A real ordinary library artifact is
   required alongside libtest; the test build cannot hide production warnings.
2. **All server features:** `--all-features`, including Lua and research-uring.
   Actual server feature names must exactly equal the package's declared
   feature set. Actual omnilua and lua-stdlib features must be exactly
   `coroutine,debug`. This is a server gate; excluded runtime-private tests
   are not claimed as executed.

For each configuration, Cargo builds libtest plus the public `tcp`,
`diagnostics_families` and `lua_cfg_closure` targets. Each chosen test is first
found exactly once in the real ELF's `--list`, then runs in its own process
with `--exact --nocapture --test-threads=1`. Acceptance requires its exact name,
one `ok`, a `1 passed; 0 failed; 0 ignored` summary, exit zero and unchanged
ELF SHA256. A zero-match invocation fails. Each process has a 90-second limit
and its own process group; errors, cancellation and timeouts reap children.

## Chosen oracles

Eleven calls are common to both configurations: compact command metadata,
mixed Native/EXEC commands with persistence reopen, native effect ownership,
maintenance/pause admission, MONITOR delivery, three public Lua capability
oracles (including embedded Memory/Write/Sync), two ordinary diagnostic
counter oracles, and the new ordinary/EXEC maxmemory admission oracle.

No-Lua also runs the exact unsupported-function RDB/live-native-row oracle.
All-features instead runs the existing live function-catalog replacement
oracle, the three unchanged eager worker ownership/reactor correctness tests,
and the new nested Lua error provenance/ignored-error accounting oracle.
That is **12 no-Lua + 16 all-feature calls, 17 distinct test names**. It is not
28 distinct tests, nor execution of all filtered libtest cases. The Lua OOM
section is conditional inside the shared memory-pressure oracle and must
execute in the all-features build.

The new public tests exercise semantic boundaries that this cfg closure must
preserve: pressure rejects an EXEC queued before the limit changes without
publishing its write; ordinary reads still work; Lua's outer OOM snapshot
still rejects unflagged scripts and admits no-writes scripts; resetting the
limit restores ordinary transactions. Nested Lua replies preserve the
already-counted native error, count their own visible errors once, and keep
ignored error objects out of ERRORSTATS while preserving failed-call counts.

## Evidence and failure handling

The artifact contains the original source/manifests and their hashes,
generated command metadata/catalog source, actual Cargo JSON, rustc commands,
dependency tree, command stdout/stderr/exit/deadline records, exact test lists,
all test outcomes, binary hashes and a file inventory. ELF/target directories
are not uploaded; their hashes are runner records, not independently rehashed
artifact bytes. Every ordinary failure is retained. A failed configuration
does not prevent the other configuration from being observed, but the overall
workflow fails if either is incomplete or fails. Cancellation does not start
another configuration. No frozen gate is retried or weakened automatically.

The original full-to-no-Lua-to-full roundtrip, old lazy-worker performance
panels, bootstrap runtime tests and A/F/G combined feature matrices are not
rerun by this bounded follow-up and are not claimed by it. Integration with
A's neutral owner/RDB/JSON composition still requires its exact-tree gates.

## Local status

The source and tooling were inspected and parsed statically only. No local
compilation, Clippy invocation, test, server or benchmark execution was done.
Remote acceptance remains pending until the raw evidence is read and audited.

## Mixed embedded continuation

The `0600b8fa` capability artifact was subsequently independently audited:
12 no-Lua and 16 all-feature exact invocations succeeded, with 17 different
test names overall. This does not include the three mixed embedded modules
that had accidentally been gated as a whole. Their ordinary/EXEC/reopen
portions are restored by the follow-up described in
`research/pr158-session-d-eager-modules/mixed-embedded-followup-20261211.md`.

`--scope mixed-embedded` selects only their three original exact names in
each configuration. The same feature/profile/build checks and no-Lua Clippy
gate apply; the older 28-call selection is not executed. The same-branch
workflow now selects this six-call follow-up and uploads a separately named
`eager-lua-mixed-embedded-evidence` artifact. The unselected integration targets
remain build inputs, not executed tests or additional passes.

The old 0600 receipts contain **zero retained generated source files** because
the old glob missed the actual Cargo output layout. The revised collector
reads actual server `build-script-executed.out_dir` fields, requires the three
command metadata/catalog/documentation files after a successful gate, copies
and hashes those files, and rejects paths outside the isolated target. It does
not infer generated source from checked-in inputs or retrofit the old ZIP.
Five offline tool controls cover both observed output layouts, missing files,
missing OUT_DIR, escaping paths and the exact follow-up selection. Running
those Python controls is not execution of the Rust tests.
