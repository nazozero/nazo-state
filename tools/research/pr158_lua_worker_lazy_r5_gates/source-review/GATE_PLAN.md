> r3 身份附记：以下生产设计与门合同继承R5；r1编译失败和r2额外oracle断言失败均完整保留。r3只移动既有GET作为同一reactor释放边界，cold667:5不变；实际两源commit/tree以root-source-publication.json和product-pins.json为准。新的共同oracle改动详见ORACLE_R3.md；运行/解析核心逐字继承c95。

# R5 最小实际门禁计划（尚未执行）

## 身份和执行顺序

基线固定 c721，common/candidate 使用同一整合 oracle；Root 生成完整 source manifest 并核对 planned tree 后发布两个实际 commit。helper 必须绑定最终 commit/tree/manifest，不以本目录 overlay 或 planned tree 冒称已有 CI 身份。common 先执行，记录完整直接冷资源观察；随后 candidate。两个臂各自真实新鲜 first-party ELF，O0 correctness 与正常 O3 产物严格分开。

第一阶段仅 full-default correctness，继续复用健康 task-scope helper 已审核的 bounded owner、Cargo 原始流、实际 rustc argv、source before/after 和完整测试 ELF 取证机制。Cargo 使用原锁；shared target 若复用依赖，server/core producer 的 fresh=false、真实 rustc 和实际目标 ELF 必须确证。不要为了编译本项而添加无关 workspace/excluded-library 单测矩阵。

## 选定目标

前十项的完整前缀是 `script::work::lifecycle_tests::`；随后一项是 embedded；最后五项是已发布的 `script::work::tests::`。Linux 需要至少两个实际可用 CPU。

| 目标 | 关注点 | common 预期 | candidate 预期 |
| --- | --- | --- | --- |
| `real_bind_defers_only_network_owner_resources_and_preserves_first_and_warm_script_routes` | 真实 bind、SCRIPT LOAD 不 offload、首 EVALSHA、EXEC/FCALL、线程独占、正常退出 | pass | pass |
| `two_reactors_share_one_first_owner_while_source_prelude_reenters_shutdown_and_blocks` | 并发首用、原 claim/wait、Source 任意 view 不在启动锁内 | pass | pass |
| `real_first_handoff_source_panic_retires_the_socket_and_keeps_terminal_sender_disconnected` | 真实网络初次 Task 已接受后的原 Source 修复、无重启 | pass | pass |
| `linux_first_worker_keeps_bind_affinity_when_its_real_reactor_is_narrowed` | 原 bind mask、窄 reactor、首次/热态 | pass | pass |
| `unused_real_tcp_owner_has_no_worker_channel_or_extra_source_lease` | 正常协议后实际 worker/channel/Source/sender 资源，先完整清理 | 精确资源断言失败 | pass |
| `terminal_shutdown_keeps_the_unused_network_owner_absent` | 真实公开 shutdown、未启用关闭、STOPPED 后冷 handoff 拒绝 | pass | pass |
| `real_spawn_refusal_exposes_its_activation_boundary_and_releases_every_owner` | test-only spawn 拒绝、明确错误阶段变化、未发布重试 | bind 拒绝后 pass | activation 拒绝/重试后 pass |
| `linux_capture_refusal_keeps_original_bind_time_inheritance_available` | capture 不可观察时原点 eager fallback | pass | pass |
| `linux_equal_inherited_mask_never_attempts_an_affinity_set` | 同 mask 不额外调用 set，首次/热态 | pass | pass |
| `linux_startup_refusal_reaps_the_thread_outside_shutdown_lock_before_retry` | affinity 初始化拒绝、失败线程 Drop 重入 active、join/重试/所有权 | pass | pass |
| `embedded::worker_lifecycle_tests::embedded_command_and_request_lua_keep_the_network_executor_unconfigured` | embedded 同步 Commands/Request、无网络 capability 或 busy lease | pass | pass |
| `panicking_worker_disconnects_before_releasing_its_claim` | 原 command-panic receiver-before-release | pass | pass |
| `failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions` | 原缺 sender/断连拒收资源 | pass | pass |
| `failed_dispatch_keeps_reactor_connections_alive` | 原 unrelated peers 存活 | pass | pass |
| `accepted_task_is_retired_when_source_panics_before_entering_its_view` | 已发布原 Source-prelude 修复 | pass | pass |
| `healthy_task_releases_runtime_delivery_and_task_tails_before_the_next_receive` | c721 健康作用域完整析构和自然 receiver EOF | pass | pass |

计划为每臂 16 次真实单测，总共 31 pass 加 1 个严格预期 baseline failure。libtest 全 inventory 由真实 ELF `--list` 获取；只声明实际列出的目标，不预造整个 crate 测试总数。每项用 exact 名称单独执行，并核对 1 项、名称、退出与 stdout/stderr。

## 基线直接断言的接受语法

只有 cold resource 目标可接受 exit 101，且必须同时具备一次实际目标执行、唯一正确失败名单、terminal marker、精确 frozen file:line:column、`assert_eq` 左 `(1, 1, 2, true)` / 右 `(0, 0, 1, false)`、精确消息，以及该测试进程恰一个目标 panic header。candidate 同目标必须 exit0、marker `(0, 0, 1, false)`、无任何 panic header。实际 assert 起始行由最终冻结源码定位后写入 pins。

其他错误、超时、信号、watchdog、0 tests、附注拼接、无关线程 panic 一律不能作为这项基线证据。保留此前 healthy/source gate 的 parser 负证据和精确匹配原则。原两个故意触发 worker/Source panic 的测试以及新增真实 Source-prelude 测试，只允许各自明确的 frozen panic origin；不能为了它们放宽所有正例。

每个注入 oracle 的 marker 要与角色预期绑定，避免 common 的早期 bind-error 分支被误报成 candidate 的首次激活/重试验证。资源观察 marker 和 layout 是实际值；不能仅靠测试返回 pass 认定 candidate 真的 lazy。

## no-Lua 与正常版

两臂各做一次最小真实 no-Lua server lib/bin build，验证 Bound 和 reactor 参数的 cfg 移除；不将它当性能臂。通过 correctness 后再复用完整正常 O3 builder，保留原 5 driver、6 ELF、profile、feature closure、freshness 与 quiescence，仅改 source identity/标签。不在本地运行大 Cargo build，不缩小 feature 来换收益。

后续原 Lua panel 必须保留至少 1000 批资格，覆盖普通控制、TCP/embedded、构造至首次累计 CPU、首请求与 warm。任何新增预算需要预先统一冻结；不得用首启延迟移出计时窗口、关闭 diagnostics 或减弱持久化换取结论。

## CPU 集合合同的静态边界

固定 CPU 环境验证 bind 快照还原与已相同 mask 不额外 set。运行中合法集合变化按内核 sched_setaffinity 合同处理：成功请求接受内核过滤；仅 EINVAL 保留当前 inherited mask，其余错误返回。此轮不改变 cgroup/cpuset、不增加动态集合异常探针，也不将静态 API 审查计作已执行测试。原 mask 不可观察仍保留 bind 点 eager fallback。

## 当前冻结计划

common tree `c505a99d95e717c3ced44ff7f7ba480222be7eb7`，candidate tree `d72e3d13adf09e588db351d8eac7640ca9147208`，sole parent 均为 c721。Root 已发布并实际 fetch 两个 R3 commit/tree，当前 CI 必须使用 product-pins.json 的真实身份。共同精确资源 assert 的冻结位置为 `crates/nazo-state-server/src/script/work_lifecycle_tests.rs:667:5`。生产文件、共同 oracle、完整 manifest 与原测试逆变换证明均在 `source-review-pins.json`。
