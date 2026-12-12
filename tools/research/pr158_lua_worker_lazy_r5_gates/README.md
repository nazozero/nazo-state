# Lua worker/channel R5：已冻结源码的实际正确性门

本 helper 只验证独立 lazy owner 生产差异及已审核的正常资源、路由、任务收尾合同。它不包含 Arc/completion/EVALSHA 性能候选，不执行性能面板，不运行被停止的其他异常复现路线。当前交付仍是源码：本地 Cargo、rustc、产品、实际单测执行均为 0。

## 不可变源

| 角色 | commit | tree |
| --- | --- | --- |
| parent/common | `175751ac1d7b483034d0e85680ad055016c2aa9e` | `c505a99d95e717c3ced44ff7f7ba480222be7eb7` |
| candidate | `2293ae00d21419a96eda023257a7f0f38e964f8b` | `d72e3d13adf09e588db351d8eac7640ca9147208` |

两叶唯一 parent 为 `c7218b734c300c207c6f69959338aad2eb4e9fb3`。每份完整 manifest 2732 条。`source-review` 保留作者源码冻结、根实际 publication 和门合同；`patches` 分离基线共同 oracle、纯生产及共同源之上的候选差异。

helper 启动时核对自己的文件、实际 workflow、普通 CI 副本与 GITHUB_SHA。产品 checkout 必须是指定 commit/tree、一个指定 parent、clean；所有覆盖文件的正文 SHA256、Git blob 和完整 source manifest 都核对，结束后重查。任何准备、格式、构建或测试失败均写入实际回执并留存原始输出。

## 执行合同

两个 Ubuntu 24.04 job 严格串行：parent 全门完成后 candidate 才启动。每臂从一个不存在的独立 target 根开始，full-default 和 without-lua 又使用不同子目录；不使用 Cargo cache 恢复 first-party 产物。每臂实际阶段计划为 24 个：manifest、两项工具链身份、格式、默认构建、ELF inventory、16 次 exact 单测、no-Lua 构建、最后 manifest。配对成功计划为 48 个已回收进程，其中 47 个 exit0 和 1 个指定 baseline exit101。

默认构建使用原 full-default feature 闭包，Rust 1.100.0，O0 correctness：CGU256、LTO off、debug0、debug assertions/overflow checks 保持。真实 Cargo JSON 的全部 local producer 必须 fresh=false，真实 `rustc -vv` 命令必须对应 core lib 与 server libtest，并逐一核对 source、feature cfg、profile 和 Cargo producer。O0 不是性能证据。

真实 libtest `--list` 保留完整 inventory，仅选择冻结的 16 个名称：10 个新网络 owner oracle、1 个 embedded Commands/Request oracle、原已发布 5 个 work tests。每项单独 `--exact --nocapture --test-threads=1`，必须实际宣布并总结一项。以完整 `GATE_PLAN.md` 为准；原测试没有被替换。

no-Lua 是明确的单个构建合同：`--no-default-features --features cluster,json,probabilistic,replication,search,sentinel,timeseries,vector --lib --bin nazo-state-server`。其他八项能力全部保留。真实 core/server lib/server bin 的 rustc cfg 与 Cargo 闭包必须匹配；所有 Lua package 均不在 actual local producer 集合。保留完整 bin ELF，但不启动该产品。每臂只计 1 个 no-Lua 构建，不能计为运行时测试。

## 结果接受边界

只有 parent 的 `unused_real_tcp_owner_has_no_worker_channel_or_extra_source_lease` 允许失败：先完成全部 owner 清理，实际 marker 为 `(1, 1, 2, true)`，然后在冻结 `work_lifecycle_tests.rs:667:5` 直接断言预期 `(0, 0, 1, false)`。该进程必须 exit101，恰一次 target 执行、恰一个指定失败、恰一个来自该文件/行/列/线程的 assert_eq panic，消息和左右 tuple 均严格核对。candidate 必须以 `(0, 0, 1, false)` marker、无 panic、exit0 通过。watchdog、qualification failure、timeout、signal、未回收子进程和额外 panic 都不成立。

其余 31 个计划正例必须 exit0。三个既定 intentional worker/Source panic 目标只接受各自冻结的单个 `nazo-lua` panic 来源和消息，不能忽略任意线程 panic。原健康 task 测试两臂都必须观察边界 `1/1/2`、外部 drop 后 `0/0/0`，并自然 recv EOF；不能把 forced loop cleanup 当作新版成功。

实际 source/worker/channel/layout、首次/热态、spawn 错误阶段、capture fallback、同 mask、未发布初始化线程回收的 marker 均按角色核验。固定 CPU 门要求运行环境至少两 CPU；不修改 cgroup/cpuset，不增加动态集合探针。Linux 合法动态过滤与仅 EINVAL inherited fallback 的静态 API 边界由根已审，不能冒称此次动态环境已测。

`owned.py`、`cargo_messages.py` 逐字继承已成功的 healthy-task helper；`evidence.py` 仅替换 schema。保留所有 raw stdout/stderr、进程 ownership/exit/quiescence、真实 Cargo/rustc 和完整 ELF gzip。每臂两份完整 ELF body，压缩前后与解压正文 SHA256 一致；默认 libtest 执行后再次核对实际 body，no-Lua bin 只构建和保留。

`compare.py` 对摘要重新验证每个实际目标、角色 marker、panic 来源、每个 owned stage、两个编译闭包、common oracle 正文与工具链/锁合同。CI green 只允许进入后续独立原 full O3 实验，不构成性能采用结论。

## 本地 helper 检查

`check_parsers.py` 的 54 个目标输出输入和 12 个编译日志输入、`check_pair.py` 的 12 个摘要输入均是明确标记的合成字符串/JSON，未启动产品、Cargo、rustc 或 profiler。它们检查 parser 拒绝错误 file/line/tuple、额外 panic、超时/信号/未回收、错误 feature/profile、遗漏目标、误报冷资源和错配闭包。实际产品门仍待发布后执行；合成输入绝不计入 31+1。

## 历史共同 fixture r2 与原始失败

原 run `48972266146` 的 parent full-default 编译报 E0597/E0505，实际 0 tests、0 libtest ELF；candidate 未执行。首轮完整 raw 与 SHA 保留。r2 只给同一 cfg(test) fixture 的拥有型 `impl Runtime<Source>` 返回值加 `use<>`，明确不捕获参数借用。生产差异及全部断言不变；rustfmt 使目标从 664:5 移至 667:5。本 helper 只更新源身份/pins/checkout 与这一精确行号，正确性运行/解析代码逐字继承。详见 `source-review/ORACLE_R2.md`。r2 的后续实际结果为 run 48974671600：14 正例通过、1 个预期冷资源断言、1 个额外观察时点断言失败；候选跳过，配对失败。原始失败未被覆盖。

## 共同 fixture r3 与严格观察边界

r3 仅把原有 GET alive→yes 往返移至 active==1 断言之前，保证同一 reactor 已完成 Finished/Permit 的释放；不增加命令、重试、睡眠，不放宽计数。整个文件字节数与行数不变，冷资源断言仍为667:5。7 个执行/解析核心文件与实际 helper c95 逐字相同，仅两checkout源、pins、共同patch和说明更新。r2原日志实际left2/right1、24owned阶段、两真实ELF及全量审计保存于 `source-review/r2-failure.json`；完整说明见 `source-review/ORACLE_R3.md`。当前r3尚未实际运行。

正常O3 helper继续绑定真实r2 pair189523/bdb9，不改变运行中构建，不将其标为r3同tree。`normal-r2-source-link.json`只记录cfg(test)单行移动与manifest差异及生产/Cargo不变的源码联系。性能与正确性结论分别保留其真实源身份。
