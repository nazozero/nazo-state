# 会话 D：CI 日志核查回执

核查时间：2026-12-11 18:01（Asia/Shanghai）。只读取日志/源码；未获取 heavy.lock，未运行构建、测试或性能。

## 四条已推送分支

| 分支 | Head SHA | Run | correctness | release-correctness | optimized / native |
|---|---|---|---|---|---|
| hooks | `f4bedd2cedeb4b932cc24325eb7142fa1a4f3d0d` | [48752824376](https://github.com/nazozero/nazo-state/actions/runs/48752824376) | success | success | skipped / skipped |
| lifecycle | `bd3d480a8c3a7fbaa6bbf4531942d2cceb2cf85b` | [48754333600](https://github.com/nazozero/nazo-state/actions/runs/48754333600) | success | success | skipped / skipped |
| bootstrap | `63de058b5d9c8de3d838a318c897e265eb5093b5` | [48754320559](https://github.com/nazozero/nazo-state/actions/runs/48754320559) | success | success | skipped / skipped |
| modules | `0519256af128d0ca0652efa6c6045c64cae98fcf` | [48755932806](https://github.com/nazozero/nazo-state/actions/runs/48755932806) | success | success | skipped / skipped |

## 确实执行的新测试

以下名称均来自原始日志中的 `test … ... ok`；原始行号、命令、suite 和日志 SHA 保存在 JSON 回执。

### hooks

- `sandbox_countdown_survives_coroutine_yield_and_resume`：1 次 ok。
- `sandbox_observer_fires_at_each_original_count_boundary`：1 次 ok。
- `count_hooks_observe_mask_interval_changes_and_suppress_reentry`：1 次 ok。
- `count_hooks_sample_the_same_instruction_positions`：1 次 ok。

- `Running unittests src/lib.rs`：123 passed / 0 failed / 1 ignored。
- `Running tests/lua_trace_hooks.rs`：4 passed / 0 failed / 0 ignored。
- `Running tests/tcp.rs`：63 passed / 0 failed / 0 ignored。

### lifecycle

- `script::work::tests::default_waiters_execute_lua_synchronously_without_an_offload_owner`：1 次 ok。
- `script::work::tests::failed_worker_start_retains_no_backend_or_runtime_owner`：1 次 ok。
- `script::work::tests::panicking_worker_disconnects_before_releasing_its_claim`：1 次 ok。
- `script::work::tests::failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions`：1 次 ok。
- `script::work::tests::failed_dispatch_keeps_reactor_connections_alive`：1 次 ok。
- `protocol::lua::cold_concurrent_lua_dispatches_and_unused_lua_both_allow_shutdown`：1 次 ok。
- `protocol::lua::lua_worker_cancellation_and_closed_peer_leave_later_dispatches_live`：1 次 ok。
- `protocol::lua::lua_worker_handoffs_preserve_pipeline_order_and_reused_connections`：1 次 ok。

- `Running unittests src/lib.rs`：128 passed / 0 failed / 1 ignored。
- `Running tests/tcp.rs`：66 passed / 0 failed / 0 ignored。

### bootstrap

- `script::vm::protected::tests::bootstrap_first_use_can_publish_from_independent_threads`：1 次 ok。
- `script::vm::protected::tests::bootstrap_cache_keeps_fixed_bytes_without_retaining_producer_vms`：1 次 ok。
- `protocol::lua_bootstrap::lua_bootstrap_concurrent_first_loads_share_only_source`：1 次 ok。
- `protocol::lua_bootstrap::lua_bootstrap_cold_warm_and_recovered_embedded_environments`：1 次 ok。
- `protocol::lua_bootstrap::lua_bootstrap_cold_warm_tcp_environments_and_native_reopen`：1 次 ok。

- `Running unittests src/lib.rs`：125 passed / 0 failed / 1 ignored。
- `Running tests/tcp.rs`：66 passed / 0 failed / 0 ignored。

### modules

- `script::work::tests::default_waiters_execute_lua_synchronously_without_an_offload_owner`：1 次 ok。
- `script::work::tests::failed_worker_start_retains_no_backend_or_runtime_owner`：1 次 ok。
- `script::work::tests::panicking_worker_disconnects_before_releasing_its_claim`：1 次 ok。
- `script::work::tests::failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions`：1 次 ok。
- `script::work::tests::failed_dispatch_keeps_reactor_connections_alive`：1 次 ok。
- `protocol::lua::cold_concurrent_lua_dispatches_and_unused_lua_both_allow_shutdown`：1 次 ok。
- `protocol::lua::lua_worker_cancellation_and_closed_peer_leave_later_dispatches_live`：1 次 ok。
- `protocol::lua_capability::lua_capability_embedded_memory_write_and_sync_keep_native_ownership`：2 次 ok。
- `protocol::lua_capability::lua_capability_discovery_and_configuration_match_compiled_commands`：2 次 ok。
- `protocol::lua_capability::lua_capability_public_dispatch_preserves_atomic_ordinary_commands`：2 次 ok。
- `protocol::lua::lua_worker_handoffs_preserve_pipeline_order_and_reused_connections`：1 次 ok。

- `Running unittests src/lib.rs`：128 passed / 0 failed / 1 ignored。
- `Running tests/tcp.rs`：69 passed / 0 failed / 0 ignored。

无默认 feature 的组合门实际计数：

| Filter | Passed | Failed |
|---|---:|---:|
| `sentinel_capability_` | 3 | 0 |
| `vector_capability_` | 4 | 0 |
| `timeseries_capability_` | 3 | 0 |
| `probabilistic_capability_` | 4 | 0 |
| `capability_` | 17 | 0 |

Lua capability 三项在 full-all-features 与 combined no-default 下各通过一次；其它禁用 gate 也没有启用 Lua。完整测试名及每条命令见 JSON。

## 未覆盖与证据边界

- `omnilua` 和另外六个 vendored Lua crate 位于 `workspace.exclude`。它们作为依赖编译成功，不代表其 crate-local tests 已运行。上述三项 `bounded_dump_tests.rs` 新测试没有出现在日志中。
- modules 的 `replication::rdb::function_snapshot_tests::unsupported_function_snapshot_keeps_live_native_rows` 没有执行：all-features 关掉该 cfg 分支，reduced gates 只选择 integration targets。
- 没有仅关闭 Lua、同时保留 Sentinel/Vector/TimeSeries/Probabilistic 全部能力的独立 CI 命令。
- 四个 push run 的 optimized-correctness/native-service 都为 skipped；不能计为优化测试或 macOS/Windows 通过。release-correctness 是 ThinLTO release build 加 Linux 故障契约检查，日志没有上述新增 Lua oracle 的命名测试执行。
- bootstrap 并发测试通过不证明 OnceLock 发布 loser 分支实际发生。

## 研究构建状态

`hook-v3/manifest.json` 报告 complete=true，结束于 `2026-12-11T09:53:00.832636+00:00`；源 HEAD 为 `22c72adb8f3307da4b93a8e5f9b623ed2b925013`。运行时研究 profile 为 O3/LTO off/debug 0/CGU 128，与 CI 默认 ThinLTO 构建分开记录。B 既有 host/build-dependency O0 变体保持原身份，不表述为所有产物均 O3。

该构建完成截面尚未开始性能实验；此回执不据构建/CI 成功推断吞吐、P99、CPU 或内存收益。

## 原始日志

- `hooks-48752824376-correctness-149872798863.log`：331509 bytes，SHA-256 `fa78bb4523eca6d758d7e6a7921cadeea97ec04f27abe3a93426adc92a432d07`。
- `lifecycle-48754333600-correctness-149877970793.log`：340061 bytes，SHA-256 `25b9f8d8f7c132216fee42ae75e1f85b025ae7e069e476c04b8fcab560a9d503`。
- `lifecycle-48754333600-release-correctness-149877970359.log`：115745 bytes，SHA-256 `ed8cef0ec8ff3397c03929a8457e8d20494b99596e66f18b6499a389e585372c`。
- `bootstrap-48754320559-correctness-149877909712.log`：339721 bytes，SHA-256 `d9877e220961beced2b33a63395b5569f3c7e664319aee4e8dabcf29f07ed126`。
- `bootstrap-48754320559-release-correctness-149877909979.log`：131869 bytes，SHA-256 `225d4ac1ca7b6a6ae602c351e3b9a0de02673569df9af1818055e016ec73b7e1`。
- `modules-48755932806-correctness-149883448428.log`：406347 bytes，SHA-256 `170cd0a1230a5ae64e83d4c9499b265967a52fd0be717416b1339bf18898cf4c`。
- `modules-48755932806-release-correctness-149883448782.log`：138990 bytes，SHA-256 `eae154a661c566b6396305711f74f49896878c97ba5a46fda046e038009ccc85`。

## 本地待验证的并发夹具修正

A 指出的四种夹具（六个源码位置）的 fixed-count Barrier 已在 lifecycle/modules 的 protocol/lua.rs 两个测试（两树同补丁），以及 bootstrap 的 owner/public 并发测试中改为每 worker 可断连 start channel。发送端集合在 scope 闭包内部，spawn 失败的 unwind 会先断开发送端，再由 scope 等待已有线程。所有线程成功创建后才发送开始信号。

三树 source manifest 已刷新且检查通过，Rustfmt 与 diff 空白检查通过；没有编译、运行测试、提交或推送。bootstrap production prefix 的字节一致性已核对。这些本地待验证修改不在上表旧 CI SHA 的覆盖范围内。

## 缺失门已准备、尚未执行

见 `pending-gates.md`。bootstrap 的独立 mini workspace 直接编译原始 runtime lib.rs 为测试根，锁定 coroutine/debug，并保留 private bounded_dump_tests；离线 lock/metadata 检查通过。modules 的仅 Lua-off 组合门要求 RDB lib 1/1 与公开 capability 3/3，命名检查器拒绝缺失、重复、忽略或失败测试；没有编译/运行这两类门。
