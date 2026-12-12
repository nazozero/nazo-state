# Candidate A: proposed serial build and execution plan (not executed)

## Scheduling and source contract

Wait for root's compiler/disk window. Current authorization is source preparation
only. No step below has been run. Use one isolated f1 checkout for both arms; do
not change the main checkout, use independent normal gates concurrently, or
create two whole-repository copies unnecessarily.

Freeze common and candidate commits from the planned trees in source-pins.json
before actual gates. Root owns this final identity/publication decision. The
common source adds only cfg(test) instrumentation. The candidate differs from it
only in script.rs and script/library.rs. Keep Cargo.toml/Cargo.lock identical to
f1; do not resolve new dependency versions or replace missing dependencies.

Check free disk before each configuration. Use CARGO_BUILD_JOBS=1 and a root-
approved shared dependency target only under exclusive scheduling. Preserve all
failures, including 0-test compile/preparation exits. A prior artifact cannot count
as a newly compiled arm.

## 1. Full default-feature private oracle gate

For each arm, serialized:

```text
cargo test --locked -p nazo-state-server --lib --no-run --message-format=json-render-diagnostics
```

Force the changed first-party server crate to compile without changing source
bytes (existing approved mtime procedure, or an accurately scoped clean). Capture
raw Cargo JSON/stderr/exit, rustc invocation/environment, source-before/source-
after checks, actual feature/producer closure and actual server fresh=false.
Dependencies may be reused only when their actual producer and source contracts
are equal. Do not force unchanged local dependency rebuilds merely to make the
log look fresh.

Extract the actual test ELF path from the Cargo compiler-artifact JSON. Record
its identity and preserve its full bytes with a hard link or verified lossless
gzip before the next arm can overwrite the path. List it, verify that the exact
seven test names exist, then execute that ELF with:

```text
script::vm::resource_tests:: --nocapture --test-threads=1
```

Require seven passed, zero failed/ignored, and no unexpected filter exclusion.
Also separately require exactly one `lua_resource_initial_owners=3` observation
for common and exactly one `lua_resource_initial_owners=0` for candidate. Store
the printed Scripts/VmCatalog layout without treating it as a normal-release
RSS measurement. All semantic assertions are identical in the two arms.

## 2. Existing config/reset integration oracle

For each arm, using the same locked/default feature contract and actual producer
recording:

```text
cargo test --locked -p nazo-state-server --test lua_runtime --no-run --message-format=json-render-diagnostics
```

Run the actual resulting integration ELF, not a guessed target path:

```text
script_and_function_settings_share_only_their_own_lifecycle --exact --nocapture --test-threads=1
```

Require one passed, no ignored test, and preserve source/ELF identity and raw
outputs. This runs the original integration test verbatim; it is not a copied
replacement based on the new implementation.

## 3. No-Lua minimal compile boundary

Once a window is available, run the same minimal no-Lua check in both arms:

```text
cargo check --locked -p nazo-state-server --no-default-features --lib --bin nazo-state-server --message-format=json-render-diagnostics
```

The purpose is only to verify the conditional compilation boundary. It executes
zero tests and is not a performance comparison or proof about full-feature costs.
No research-uring or unrelated feature matrix is proposed for this two-file change.

## 4. Existing TCP RNG and recovery contracts on scheduled normal artifacts

After the paired correctness gate, use true f1-derived full-feature normal O3
service artifacts. Reuse the reviewed normal-builder flags/driver closure; do
not run a local unbounded release build during unrelated performance windows.

Invoke the unchanged inherited `tools/redis_compat/lua_random.py::run` for both
service ELFs under its original Memory and sync-group modes. Keep both RESP2 and
RESP3 and all original operations. Compare the entire ordered returned row lists
between common and candidate, preserving all raw server/driver outputs and any
failure. If the retained reference Redis artifact is available, also reuse the
script's original reference comparison without changing its command contract.
Do not download or substitute a different reference silently.

Reuse the retained native Lua bootstrap/recovery oracles for Memory/Write/Sync
once their actual source/producer is verified; preserve their complete original
assertions. This plan does not authorize broad new workload matrices or claim
that these inherited tests have been executed on candidate A.

## 5. Targeted negative controls and performance decision

Before adopting the new owner tests as sufficient, root may schedule small
negative controls against a disposable candidate source: initialize a missing
config on flush, reset the RNG on flush, or use distinct configs for concurrent
first VMs. The applicable empty-owner/shared-sequence/identity oracle must fail.
No negative control has been generated or run in this source packet.

Only after real correctness and normal producer verification should root schedule
paired full-feature ordinary TCP/embedded and first-use/steady Lua experiments.
Keep candidate A independent from worker, busy and completion candidates. Measure
throughput/P99/CPU/memory and include cold initialization. A source-level allocation
reduction alone is not acceptance.
