# Native on-demand Lua resource correctness

This gate validates the on-demand product on A's native EngineSource/View architecture. It is a correctness gate, not a performance result. The baseline architecture is `7b434a55b2d6718453ed5857234efed7c9eda8cb`; the executable candidate is the workflow's exact immutable Git SHA and tree, recorded in the receipt. No local Rust build or product execution was performed when this gate was prepared.

## Actual execution scope

The workflow builds one `nazo-state-server --lib --release` test executable with the native workspace profile: opt-level 3, ThinLTO, debug level 1, and one codegen unit. It does not substitute the previous completion study's O3/LTO-off/CGU128 profile. Cargo JSON verifies the actual server feature closure and runtime dependency features; the emitted rustc command verifies actual LTO, debug, codegen units, optimization, and features. Rust and Cargo must both report 1.100.0. Linux ELF bytes, hashes, compiler artifacts, actual commands, source identities, raw stdout, stderr, and every outcome are retained.

The normal executable runs exactly eleven named tests, each separately with `--exact --test-threads=1 --show-output`:

| Group | Exact suffixes under the named module |
| --- | --- |
| `script::work::resource_tests` | `default_and_empty_script_administration_leave_owner_resources_uninitialized`; `registering_an_unused_source_starts_nothing_and_drop_releases_its_only_lease`; `cold_start_failure_returns_resources_then_same_registration_retries_once`; `stopped_lifecycle_rejects_first_dispatch_without_starting_a_worker`; `failed_shutdown_save_restores_admission_for_the_first_lua_dispatch` |
| `script::library::resource_tests` | `untouched_catalog_observation_and_reset_do_not_create_config_or_random`; `existing_config_callbacks_observe_reset_without_replacing_config_or_random`; `eval_function_and_flush_share_one_random_sequence_per_runtime` |
| `script::work::tests` | `panicking_worker_disconnects_before_releasing_its_claim`; `failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions`; `failed_dispatch_keeps_reactor_connections_alive` |

The shared Embedded/TCP public cache contract remains a separate common-parent gate in the performance builder. This workflow does not duplicate the old correctness or performance panels.

## Real stopped-before-dispatch oracle

The new test registers a real native source, parses a buffered EVAL through `Connection::step_with_session`, and obtains the real offload claim. It then sends SHUTDOWN NOW through another real connection using the bound native shutdown lifecycle. It waits for terminal shutdown, closure of the first connection Record, and release of the shutdown source callback. Only then does it call the actual Executor dispatch with the original claimed connection and actual Permit.

The candidate must reject that first dispatch with NotConnected, without invoking the spawn seam, creating a sender, initializing Lua Config, entering a Lua worker View, or publishing a completion. It must close the socket, return the Permit, release busy, and release source and Waiters ownership when the runtime is dropped. The source helper independently counts entries and exits on the actual `nazo-shutdown` and `nazo-lua` owner threads: shutdown's one native View is not counted as a Lua start. The positive observation is emitted only after all assertions pass and its complete typed fields are checked by the runner.

## One precise counterfactual

After preserving the normal ELF, the runner removes only the following permission check from `Shutdown::with_start`:

```rust
if self.stopped() {
    return Err(io::ErrorKind::NotConnected.into());
}
```

The existing `active` mutex, the `with_start` call, Weak upgrade, worker-start implementation, tests, and all other product code remain identical. A fresh compilation of the changed server test target is retained as a second ELF; dependencies may reuse the same isolated target, but their actual runtime library identities must remain byte-identical. The negative ELF must differ from the normal ELF. The unchanged test must execute exactly once and fail with libtest exit 101 at its dispatch-rejection assertion, with the unique `D_LUA_STOPPED_COLD_START_FENCE` marker and an exact matching source location. A build failure, zero-test match, unrelated panic, timeout, signal, wrong assertion, or ignored test is a gate failure.

The source is restored in `finally`; all recorded production/test input hashes and the source manifest must match before normal gates continue. The eleven normal tests execute from the preserved normal ELF, whose identity is rechecked before and after every invocation. A negative failure is retained and does not hide later normal outcomes. No third compilation is needed to execute that already identified normal executable.

This negative proves rejection when STOPPED is already published. It does **not** dynamically prove the opposite overlapping start/stop order. Linear ordering across the check and spawn is a source argument: the cold helper holds the same existing mutex used by terminal publication across its start closure. The runner preserves and checks that specific source boundary; it does not present a synthetic mutex model as a real concurrent experiment. PREPARING, WAITING, and FINISHING remain eligible until terminal STOPPED, preserving shutdown-failure recovery behavior.

## Real shutdown failure and recovery

The additional positive configures a real existing temporary directory and a valid `blocked.rdb` base filename through CONFIG SET. That target is an owned nonempty directory, so native snapshot publication cannot rename a regular temporary file over it, even when tests run as root. The test sends actual SHUTDOWN SAVE NOW through its bound native source and verifies the actual failure RESP, the retained marker directory, removal of the temporary snapshot, one shutdown View exit, and the absence of terminal STOPPED or a closed client Record.

The same registered source then receives its first EVAL through the actual connection/offload/dispatch path. The test requires the Lua reply, one worker start, one real Lua View, the expected completion, busy release, socket EOF, Permit return, and bounded native-source/Waiters release. The runner independently validates the complete recovery observation. This is a post-failure recovery experiment; it does not claim dynamic coverage of every PREPARING/WAITING/FINISHING interleaving. Those phases remain governed by the existing admission and lifecycle lock order.

## Evidence controls and invocation

The Cargo parser retains recognized JSON and accepts only Cargo's bracketed build-script prefix or blank non-JSON lines. It requires exactly one successful terminal `build-finished` message; leading whitespace cannot cause malformed JSON to be ignored. This rule follows the maintained completion-owner parser, with streaming input to bound memory. Synthetic Python controls also cover wrong actual profile/features, zero or wrong exact names, missing or duplicate observations, wrong source namespaces, ambiguous marker failures, and changes outside the declared negative helper.

```sh
python3 -m unittest discover -s tools/redis_compat/on_demand_gate -p 'test_*.py' -v
python3 tools/redis_compat/on_demand_gate/run.py \
  --repository "$GITHUB_WORKSPACE" \
  --candidate "$CANDIDATE_SHA" \
  --output "$RUNNER_TEMP/on-demand-resource-evidence" \
  --target "$RUNNER_TEMP/on-demand-resource-target"
```

Evidence and the fresh target must be outside the checkout. The checkout must start clean; externally supplied profile/rustc overrides are rejected. Partial receipts and raw output are retained, and neither a failed negative nor a failed normal exact is retried. GitHub Actions provides resource isolation; this workflow should not be run on the shared performance host while another session owns its resource lock.
