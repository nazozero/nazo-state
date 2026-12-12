# TS registered metadata — 62 项正常门禁

状态：仅源码准备；未编译、运行门禁或测量。两实际来源叶是
parent `7897f5433ca6c3f60ed6146b14653ce1d3c45a44` / `a569866097b8715d02ccd94b2ea3735691585b85`，
candidate `4122058f62439f85c22223839a4e56d24cc1f077` / `de4d27cfce7495e57b42b21dc37de2ffcfa6ece0`，
共同 sole parent `ec86cb65ba8d9733c42106495a9ace0e43ab317e`。这不是最新 PR 组合。

生产差异仅 metadata.rs 的共享非递归 registered 查找；两共同测试在两臂完全相同。
`gate-plan.json` 继承已审核的 15/10/6 每臂名单，共 62 正例、0 预期失败进程；
参数拒绝由正常测试中的断言验证，不接受 exit101、超时、零测试或无关 panic。
full / timeseries,cluster 无 Lua（实际含 replication）/ Lua 无 TimeSeries 三配置不增减。
具体覆盖包含 metadata 完整条目身份、family、五个 native operation、ACL/auth/DB/EXEC、
实际 TCP、embedded command/request、Memory/Write/Sync/reopen 和 full Sentinel。

producer 从已实际审计的 Tracking helper `3c4e6850c7b48694cf5d1a0b3e87902eaebbea25` 派生。owned.py、cargo_messages.py
逐字保留；Evidence 仅标签变化。正例判定器除了标签与沿用原 TS 240s 上限外逐字保留。
改动为三个目标、冻结 roster、特性表、源码身份与声明。每配置 fresh target，实际 Cargo
本地 producer 全 fresh=false；真实 rustc --cfg 必须逐目标与 Cargo 及期望 closure 全等。
Rust1.100 / O0 / CGU256 / LTO off / debug0 / checks on，原 45min build / 60min 总界限不变。
source sole-parent 从实际 commit header 读取，不将浅克隆的 rev-list 边界误当 lineage。

每格保留 server-lib-test、tcp-integration、embedded-commands-integration 三真实测试 ELF，
另保留 TCP 测试实际启动的 Cargo server-bin，共 4；六格共 24 ELF。不是 24 项测试。
实际完整 --list 输出保存，选定名字必须各存在一次；只执行原 62 项。每项精确名字、
1 passed、0 failed/ignored、exit0、无 thread panic，所有进程组实际 waited/quiescent。
完整压缩正文与日志、actual rustc/Cargo、源码/manifest/owner/错误均归档。
两臂测试区字节、完整 inventory、依赖 closure/工具链/helper 需相同。
真实 producer 已独立证明后，若某 ELF 最终相同则明示，不能据此捏造不同正文或收益。

研究分支 `research/pr158-ts-metadata-registered-r1-gates`；仅该分支从原 ci.yml push 排除，原 PR/main CI 正文不变。
helper checkout、产品 checkout、target、证据目录分离；workflow fail-fast=false，
max-parallel=2，失败依然保留归档。不会自动发布或更新 PR。

正常 O3 六 ELF 构建使用另一独立 helper；此 O0 正确性结果不能替代 normal 产物、原378
普通路径或 active27/embedded18 性能证据。原 Commands SET P99 +13.40/+16.28% 等全部
不利结果仍约束采用。原本 source 审查或其他 source 的绿门不得算本组合已过。
