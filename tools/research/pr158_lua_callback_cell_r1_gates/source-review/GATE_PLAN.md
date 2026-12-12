# Callback cell candidate gate plan — not executed

Freeze common/candidate on c776 with identical common/callback_contract.rs and complete product source manifests. Only the private callback payload/guard location differs in production. Do not stack registry Entry, Arc owner or completion-event changes.

## Minimal semantic gate

Compile the same external Rust test file against the actual omnilua and lua_vm dependency artifacts from each arm's captured Cargo closure. The intended minimal feature closure is the service's actual omnilua no-default + coroutine/debug; the oracle uses neither package, IO nor async. Require actual crate versions and local source paths, Rust 1.100.0 and identical codegen flags. Do not link omnilua from one closure with lua_vm from another.

Use the reviewed gate-owned external harness or explicit rustc --test based on actual captured Cargo artifact paths. The Lua crates are excluded from the workspace; their normalized Cargo.toml can list absent tests. No missing/autodiscovery-disabled target counts as a test pass. Only the changed omnilua producer must be rebuilt for the second source arm; identical dependency reuse is allowed with captured producer identity, but first-party freshness for changed source must be proved by actual fresh=false Cargo output and the executable body, not an mtime assumption or file label. Preserve per-arm ELFs before another arm can overwrite them.

Expected seven complete test names:

- nested_coroutine_callbacks_restore_parent_arguments_and_gc_roots
- error_and_panic_restore_parent_state_with_traceback_capture
- unrooted_callback_releases_capture_once_after_gc
- last_function_handle_owns_state_without_a_callback_cycle
- scoped_callback_coroutine_calls_keep_invalidation_and_borrow_rules
- userdata_method_callbacks_keep_the_current_coroutine_stack
- retained_public_payload_after_owner_drop_keeps_original_fallback_error

Run the complete ELF with --test-threads=1 --nocapture, recording --list names, actual announced and passed counts, stderr, exit and quiescence. Record GC environment; the ordinary non-quarantine contract is required and no assertion is skipped. A captured intentional Rust panic may write the usual panic hook output while the test verifies its converted Lua error. Common must pass the same source before interpreting the candidate. Preserve all setup/typechecking/runtime failures.

The previously rejected registry cache counterexample can use the unchanged VM producer as a retained independent guard, but is not a substitute for callback lifecycle tests. Existing service bootstrap, config/runtime lifecycle, Lua memory-limit and unchanged TCP RNG contracts must use the newly frozen product pair. Do not borrow the older Arc pair's O0 result.

## Normal evidence and performance

Reuse the original full-default O3/ThinLTO/debug1/CGU1/jobs1 server + five-driver recipe, complete workspace locked fetch, source manifests, local freshness, actual rustc commands and full ELF bodies. Normal library and executable artifacts must be from the same real build. O0 semantic artifacts do not stand in for normal performance artifacts.

Measure original matched TCP and embedded Lua construction/invocation panels and ordinary GET/SET controls under full functionality. Include returned data and persistent state verification, warm/cold distinction, A/A replicates and process scheduling/quiescence. The specific hypotheses are less host-callback construction allocation/indirection and no regression in warm callback dispatch or non-Lua paths. Quantify P99/CPU/throughput/RSS from real normal artifacts; a private cell size calculation or a microbenchmark cannot adopt this change. Do not weaken memory semantics, turn off tracebacks, prebuild callbacks outside the measured contract, or move setup to an unmeasured phase.
