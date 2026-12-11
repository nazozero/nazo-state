# R4 full-Lua declaration compatibility — reconstructed after executor reset

This is a new source reconstruction. The pre-reset R4 draft was written and parsed, but its final freeze failed before reading the vanished R3 receipt. No historical frozen R4 hash or new full-build result is claimed. Recovered baseline files must pass the exact 14 R3 hashes before generation.

The workload protocol stays pr158-lua-recovery-r1. Rust driver, Lua scripts, case definitions, summary and frozen-originals remain byte-identical to R3. The new builder kind is single-normal-cargo-recovery-r4. Normal full service lib+bin build, codegen flags and direct links are unchanged; the expected service feature set adds lua. Native's eight-feature full service union remains exact.

The intended source is 777b34d41a4ee76b7d3711656dc305e1cc6705f5, tree 985380ec8ed71eb2c5f654e78fb46080aa1cd5b0. Before reset its service Cargo blob was actually read as 828f614764674379204aad0605359710306f470a, SHA256 6a0c5c582d045960247298ec61a9e525db5c920ac4e52df2a9f0b18eb080b5a7. Root Cargo.toml/Cargo.lock matched ff77. Default adds lua; lua enables omnilua and nazo-lua-libraries; timeseries implies lua. Those are source observations, not an actual new full O3 build. The no-Lua CI normal closures are different contracts and cannot be used for this comparison.

The reader accepts only the embedded exact 14 R3 hashes plus ff77/tree82962894fa8e6c5352cd4571bdc129732144ab45 or b477/tree4d3c2dd9b72d7322c34f849c5098226a4846e5ee, or this R4's exact current 14 helper hashes. Old files/manifests are never rewritten. Since local artifacts were lost in the reset, old ELFs must first be reacquired from their original retained CI archive and independently verified; no local reuse has yet occurred after reset.

Before comparison, each role proves complete normal full-build schema/profile, exact first-party Native and service features, true local source paths/freshness and server build-script/lib/bin roster. The stored raw feature union must equal its artifact records. Only R4's copied feature list for the proved first-party service package loses exactly one lua marker. R3 loses nothing. This is applied to that package's three normal targets, not similarly named dependencies. Original manifests and feature lists remain unchanged; normalized contracts are separate runner metadata.

Every other package identity/version, target metadata, feature, profile and artifact multiplicity is retained. Repository source paths become relative solely for worktree comparison; external cache/output/source roots remain provenance rather than cross-role equality. Original Rust/profile/environment comparisons remain; Cargo version equality is added. All child execution, timing, histogram, reply/final-state and phase functions are unchanged.

Reject incomplete/unknown schemas; changed, missing or extra source hashes; unknown legacy products; legacy lua markers; new missing/duplicate lua; differing service target features; changed Native features; missing library/bin/build-script; test or reused-local artifacts; outside-repository first-party paths; mismatch between inline and retained base; removed Lua producers; any other dependency feature/version/profile or multiplicity change; different compiler/profile; or changed immutable driver/script. These are source-level rejection requirements, not executed synthetic classifications.

Binary/base/preclean/control-manifest hash checks remain. Normal dependency byte identities are still recorded before/after linking by the unchanged build process. Intended source code differences between product revisions are not normalized away. Matching declarations is not evidence of equivalent execution cost or acceptance.

No helper, compiler, product, service or measurement is run by this source packet. Root must review the reconstructed delta, execute any pure metadata classifier checks, build a fresh full 777b closure, and retain actual link/ELF identities. No failed build or vanished raw sample is inherited. The interrupted final 90-cell run cannot be accepted; missing prior raw observations cannot be rebuilt from medians.

The following R3 workload plan is retained verbatim. Historical status statements describe R3; this prefix is the only declaration-compatibility amendment.

---

# PR #158 Lua workload recovery r3 — current JSON feature contract

Status: newly reconstructed source only. No compile, functional execution or performance result belongs to this revision yet. The prior transient workspace and its private release caches are unavailable. The published isolation checkpoint restored the complete Lua v1 source bytes, so this revision derives from that immutable source and adds two workloads. It does not recreate or consume failed-build resume v2/v4 wrappers, deleted rlibs or unpublished historical raw results.

The original tools/redis_compat/pr158_performance files remain unchanged. Their exact hashes are listed in frozen-originals.json. The independent driver keeps the published v1 histogram, barrier and measured-loop method. The Python runner continues to use original process/resource, CPU-affinity, pooled-histogram, storage and reopen helpers only after verifying every immutable harness hash. Newly written sources and executables receive their own identities; source-only checks are not evidence that the new driver has run.

## Request and execution contracts

Every comparison uses equal method, API, values, batch size, durability, CPU masks, feature sets, compiler flags, shard count and limits. TCP with one or four clients uses the same wire executable for all roles. Embedded commands use either EmbeddedConnection::command or borrowed RESP EmbeddedConnection::request. Both are real full service execution paths; there is no substitution with the Native API. RESP2 is fixed in the performance driver; the source's shared functional gates separately cover RESP2/3.

Memory, native Write and native Sync are distinct contracts. Four-client TCP Write/Sync use the original server helper's corresponding group mode, recorded explicitly. TCP CPU/RSS/PSS cover the service; embedded measurements cover the runtime and driver in the same process, including prepared frames and histogram storage. These absolute memory boundaries differ, so compare source roles within an API, not absolute TCP versus embedded memory.

Each work unit invokes an actual EVAL, EVALSHA or FCALL:

| Workload | Lua behavior | Outer commands per unit | Storage bridge calls per unit |
| --- | --- | ---: | ---: |
| read | MGET all prepared private keys | 1 | 1 |
| write_read | MSET every private key, then MGET | 1 | 2 |
| set_value | SET the one private key, return the argument bytes | 1 | 1 |
| compute | Sum integers 1 through 100, return 5050 | 1 | 0 |

The original read.lua and write_read.lua bytes are preserved. The two new scripts have separately checked SHA1 SCRIPT LOAD responses. The generated library contains equivalent callback bodies for all four workloads, registered through the legal FUNCTION-load environment; it does not access restricted globals at load time. Preparation returns the exact library name. Reopening FCALL always calls the persisted read callback without reloading the library, including after compute or set_value, so the definition's persistence and stored value are checked independently of the measured callback.

All write workloads alternate two fixed deterministic binary values that differ in every byte. Successful replies are checked in full. The single SET workload checks the returned bytes and ordinary MGET fences after the first invocation, warmup and measured interval; acknowledged persistent results are checked after reopening. This keeps the requested single-write return-value contract and does not replace it with a second read inside the timed Lua script. It does not assert every intermediate write using an additional bridge call. Existing functional gates remain required for general command and durability semantics.

Compute receives zero Lua keys and zero ARGV entries. It still shares one ordinary prepared state key and its setup/terminal/reopen checks with the other cases. This setup happens outside the warm measurement and remains visible in startup/process CPU and storage accounting. The case's `keys=1` describes the ordinary prepared state, not Lua key count for compute.

The v1 KV control remains MGET or the ordinary MSET+MGET pair. A two-command ordinary write/read pair is not atomic like one Lua invocation. Only compare source roles within the same method and contract. The new set_value and compute workloads require Lua and one prepared key; the validator rejects KV or multiple keys for these workloads. Additional ordinary GET/SET controls use the unchanged original driver, built from the same normal full-feature library closure.

## Cold lifecycle and warm interval

Every cell creates a fresh service or embedded runtime and fresh native directory. Ordinary KV setup and histogram prefaulting precede Lua and are charged through startup wall components and absolute process CPU snapshots. No Lua-specific preparation occurs before the prepare_ready barrier.

1. At prepare_ready, snapshot CPU, RSS/PSS, peak RSS and thread names.
2. One leader performs SCRIPT LOAD for EVALSHA or FUNCTION LOAD for FCALL. EVAL and KV have no preparation command. A PING on that connection fences completion/handoff. All clients reach prepared before release.
3. Each client executes exactly one first work unit. The individual elapsed time includes reply-byte verification. An ordinary MGET verifies state and fences handoff. Snapshot resources at first_measured.
4. Run four warmup batches and a terminal-state check, excluded from warm throughput/CPU. Snapshot at ready.
5. Measure the original closed-loop target/minimum/hard-cap interval and nearest-rank histogram. At measured, snapshot resources; a final MGET after barrier release is outside the warm interval.

Keep preparation latency, preparation fence, per-client first invocation, first verification fence, phase wall time, preparation CPU, first CPU, all startup components and absolute pre-Lua/through-first CPU. The complete observed startup-through-first wall sum excludes the runner's sampling gaps and is labelled accordingly. It is not an uninterrupted wall stopwatch. A lazy worker's delayed creation must remain visible rather than being compared only against a parent whose creation happened before Lua preparation.

Four-client TCP first use is one concurrent wave against one fresh runtime, not four independent cold samples. Ordinary embedded modes have one measured connection in this driver; this driver does not claim an embedded four-connection concurrent cold wave. A separate shared-runtime lifecycle oracle is required for that boundary. One first invocation is not a cold P99. FCALL preparation may already start the worker, so its later first invocation is not automatically worker startup. EVALSHA source-cache loading does not imply compiled-bytecode caching.

Warm P99 is the original whole-batch histogram upper bound including reply checking. The minimum of 1000 completed batches per client is a reporting gate, not a precision guarantee. Fewer samples in smoke remain functional evidence only. Zero measured batches fail. Caps, minima and adverse observations are preserved; do not silently drop a slow or capped cell from a comparison.

## Case definitions and repeated experiments

panel.json has 40 initial Memory case definitions: four surfaces times three Lua methods times read/set_value/compute, plus four ordinary KV read controls. Each uses one prepared key, 32-byte binary values, 16-byte keys and 16 work units per batch. The original read/write_read shapes remain supported for explicitly recorded follow-up panels; the driver is not restricted to these case sizes.

smoke.json has 144 definitions: four surfaces times Memory/Write/Sync times three Lua methods times all four workloads. These are definitions, not completed cells; actual cells multiply by roles and randomized paired blocks. Select explicit IDs when a diagnostic subset is necessary and record that selection. Complete the required durability/method/API coverage before broad acceptance. The runner supports aliases of the same complete manifest as an A/A diagnostic; A/A measures environmental repeatability and does not count as a source change.

## Persistence and bounds

The conservative WAL budget charges complete rewritten values plus per-key overhead for setup, the first call, all four warmup batches and every measured batch, independently of candidate-specific savings. set_value is charged as a write, just like write_read. Compute/read still pay ordinary setup writes. Function-library preparation bytes are charged separately. Budgets are common across roles and all actual WAL/storage sizes remain in raw results.

After terminal acknowledgements, persistent TCP cells use service SIGKILL followed by reopening the same native directory. Embedded cells use normal driver exit followed by reopening. Every private key is checked exactly. FCALL also verifies the persisted read callback without a new FUNCTION LOAD. SCRIPT-cache persistence is not assumed. This is a reopen test, not a power-loss, fsync-hardware or crash-atomicity proof.

The runner retains protocol rows, command lines, per-client samples, histograms, resource snapshots, native storage sizes, reopen logs and failures. SIGTERM becomes an exception so owned child/service finally blocks run. On exceptions, partial evidence is copied before the temporary directory is removed. Only the root agent runs services and must retain its global ownership/cancellation boundaries.

## One normal Cargo closure per role

build.py is a new explicitly labelled builder, not an invocation or continuation of the original performance builder. It verifies and imports the immutable builder only for source identity helpers. It acquires the original target lock for the whole operation, requires clean committed source, records Cargo metadata and cleans all repository-local producer packages, including patched Lua crates. The owner supplies its own target and a fresh disjoint evidence directory; no external worktree or cache is adopted.

The helper then runs one Cargo command for the full default nazo-state-server --lib and --bin together. It uses the exact release optimization contract: O3, ThinLTO, debug information1, core codegen-units1 and explicit service codegen-units128. It clears release profile and rustc wrapper/flag overrides as the original CI builder does. Optional compile CPU affinity changes scheduling only, records requested and observed CPU sets, and is not a weaker compilation profile.

The actual normal artifact stream must report success, fresh direct service/native libraries with exact source paths, release profile and full feature arrays, plus freshly compiled repository-local producer rows. Server features are default, json, sentinel, vector, timeseries and probabilistic. Native has fixed-clock, key-watch, json, search, persistence, vector, timeseries and probabilistic, with no Native default marker. Extra research-uring is not allowed in this contract. These are expected arrays until actual compiler messages verify them.

After that one Cargo build, the helper captures all announced normal rlib/.so identities by exact absolute path, including distinct dependency-closure variants. It does not collapse libraries by package/target/features/profile: the old cobs/postcard validator failure demonstrated that those fields are not a unique artifact identity. Before and after every direct rustc link it checks the complete captured closure. No other Cargo invocation rebuilds the service or Native for adapters. The same normal server/native rlibs are passed explicitly as --extern to both the original control and Lua embedded drivers. Normal binaries, raw Cargo streams, exact link argv, source identities, compiler versions, library hashes and all failure stages are retained.

The helper freezes server plus five linked diagnostic executables: original Native, original wire, original EmbeddedCommands, Lua wire and Lua EmbeddedCommands. The original Native driver is linked to the full service feature union, not to a Native-default build; its main purpose here is original-runner shard queries and optional correctly labelled full-feature ordinary controls. The Lua manifest exposes only TCP/TCP4/commands/request. The separate controls manifest supports the unchanged original runner and explicitly records the full-feature Native contract. This adds links, not another Cargo build.

Every child is created in an owned process group. All operations after Popen, including receipt writes, are inside try/finally. Failure, timeout and interruption signal only that owned group and reap its leader before final I/O. A successful Cargo process followed by validation failure remains recorded as successful compilation with a failed validator; it is not relabelled as a compiler failure. The new helper has no failed-build inheritance or automatic weakened-profile retry. Root must review any actual failure and retain the original output directory.

## Required gates before interpretation

The exact new source roles need shared semantic tests, including Lua worker lifecycle/concurrent admission where relevant. Compile and link this revision only after source peer review. Run actual smoke across declared methods/APIs/durability and verify intentional response mismatch rejection. Then collect randomized paired warm panels, repeated fresh cold cells and ordinary controls, including same-binary A/A. Preserve worse measurements. Inspect throughput, warm batch P99, CPU per work unit, full startup and preparation costs, memory and thread transitions separately; do not infer global performance acceptance from one improvement.

At preparation time only Python AST, JSON structure, exact source/hash comparisons and rustfmt syntax/format checks are permitted. None of the pending runtime gates is implied by this plan or by historical v1 outputs.

## Revision 2: explicit observed profile fields

The r1 source and its independent peer receipt remain frozen and unexecuted. The source peer found that the normal library/server validators asserted O3 and disabled debug assertions but did not explicitly compare the available Cargo `debuginfo` and `overflow_checks` fields. Revision2 adds `debuginfo == 1` and `overflow_checks is False` for both direct normal libraries and the server binary, and changes the builder-kind identity so older manifests cannot be accepted by this revision. No actual mismatched compilation was observed; this corrects source validation before execution.

The Rust driver, scripts, phase/barrier method, runner and summary are byte-identical to r1. Their output format remains `pr158-lua-recovery-r1`; builder provenance is `single-normal-cargo-recovery-r2`, with all files hashed in its new source receipt. Product CGU/LTO are evidenced by checked-in profile, explicit Cargo config and cleared overrides, not by a captured per-rustc Cargo backend argv stream. Direct diagnostic-driver rustc argv are captured exactly. No broader backend observation is claimed.


## Revision 3: current default JSON feature identity

Revision 2 and its source peer remain frozen and unexecuted. The accepted service JSON capability is now a named default feature; the Native dependency still has `default-features = false`, and Search still brings Native JSON into this full build. Revision 3 therefore requires the actual service library and binary feature array to be exactly `[default, json, probabilistic, sentinel, timeseries, vector]`. The expected Native feature array is unchanged: `[fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries, vector]`, without the Native default marker. These are source-derived expectations, not an assertion that a build or test has run.

The expectation was checked against the immutable JSON-plus-Lua source commit `c96ca4d60efbfec567f82abd94fa2a1630710ef7`. That commit is not substituted for the actual role identity: the caller supplies each clean, committed source role, and the builder records its actual source/tree, actual Cargo feature rows and complete normal-library closure. Root must select the latest matching parent/candidate roles and their correctness gates. This helper does not describe the research Lua change as accepted or its CI as passed.

The only executable-source changes from revision 2 are the service feature expectation and builder-kind identity `single-normal-cargo-recovery-r3`, including the manifest reader's exact kind check. Driver, Lua scripts, runner, summary, cases, child ownership, release flags, profile validation and link closure checks are byte-identical to revision 2. The driver output version remains `pr158-lua-recovery-r1`; manifests from the earlier builder kinds are rejected. All current source files receive new recorded identities. No prior vanished cache, old failed-build inheritance or product benchmark branch is introduced.
