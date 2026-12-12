# Lua worker lazy R5：R3 实际正确性原始证据复核

## 本轮结论

远端 run **48977054490** 的两臂共 **32 次实际测试**已从原始 stdout/stderr、真实测试 ELF、Cargo 输出及所有者收尾记录独立复核：**31 项通过，1 项为预先固定的父本 cold 资源断言反证**。没有额外失败、超时或未知 panic。两次 no-Lua 构建实际完成；没有运行 no-Lua 产品或本地产品，没有执行本地编译或性能测试。本结论支持继续正常构建和公平性能实验，**不构成性能采纳或 PR 全局任务完成**。

父本与候选的 raw 摄取、两个独立 arm auditor 以及 pair auditor 均实际 exit 0。最初 pair ZIP 成员名假定为 `pair.json`，实际为 `paired-verification.json`；这一次本地纯摄取准备断言及原 ZIP 已保留，随后按实际固定成员核验，未改产品、测试或门禁 parser。

## 固定身份

|对象|commit|tree|
|---|---|---|
|R3 gate helper|cdef32b5168ad7de707fadf7ee0e86cdd201ea4e|e6840afb92d1d59513ac6c808407a0c202ea9738|
|R3 parent/common|175751ac1d7b483034d0e85680ad055016c2aa9e|c505a99d95e717c3ced44ff7f7ba480222be7eb7|
|R3 candidate|2293ae00d21419a96eda023257a7f0f38e964f8b|d72e3d13adf09e588db351d8eac7640ca9147208|

Helper 唯一父本为 c95eb403，两个产品叶唯一父本均为 c7218b73。实际 Git commit/tree/parent、全部 26 helper payload、23 个运行包文件、产品的 6/14 个 source/blob 及 2732 路径 manifest 清单均复核。Source checkout 前后保持一致且 clean。共同 Cargo / 测试文件逐字节相等，153 项 registry source/version/checksum 与真实 Cargo.lock 一致。

## 实际执行与产物

|项目|parent|candidate|合计|
|---|---:|---:|---:|
|实际单项测试|16|16|32|
|通过|15|16|31|
|预期 cold 精确反证|1|0|1|
|其他失败|0|0|0|
|owned stages|24|24|48|
|exit 0 stages|23|24|47|
|指定 target exit 101|1|0|1|
|真实 no-Lua 构建|1|1|2|
|完整 ELF 正文核验|2|2|4|

每个测试执行参数均是实际 full-default libtest ELF + 精确 test 名 + `--exact --nocapture --test-threads=1`。两臂完整 inventory 都为 261 项，选定共同 16 项逐一真实执行；没有把列出测试等同执行。两条 libtest 与两条 no-Lua Cargo 原始 JSON/verbose stderr 的 fresh first-party producer、实际 rustc argv、O0/CGU256/LTO off/debug0 配置和 feature 闭包全部核对。四个实际 ELF 完整正文从原 ZIP 中流式解压 SHA256；不落裸 ELF。ZIP 全 CRC 到 EOF、tar 每个成员和 producer receipt 全相等，独立 summary ZIP 与 raw 内 summary 同字节。

所有 48 个阶段均实际 waited、quiescent，零 timeout、零 signal、零 interruption。只有父本 cold 目标退出 101；其断言必须精确位于 `work_lifecycle_tests.rs:667:5`，实际 left `(1, 1, 2, true)`、right `(0, 0, 1, false)`，并且 worker/source 清理已完成。已知测试产生的 worker panic 按固定源路径、行列及立即下一行 message 精确核对；其余目标不允许额外 panic。

## 已证的资源边界与代价

未调用 Lua 的真实 TCP owner：parent 为 sender=true、worker=1、Source owners=2；candidate 为 sender=false、worker=0、Source owners=1，views=0。两臂最终 source_drops=1、all_owners_retired=true。真实初次调用、后续 warm 路由、两个 reactor 共用 owner、原健康任务完整析构、关闭回收和 embedded 同步路径均在共同 gate 内真实执行。健康任务边界仍是 waiters/completions/wake=`1/1/2`，外部 owner drop 后=`0/0/0`，最终自然退出，未强制跳出循环。

|实测结构体大小（bytes）|parent|candidate|增量|
|---|---:|---:|---:|
|Executor|32|40|+8|
|Waiters|1256|1264|+8|
|Runtime|16|152|+136|

因此，只能说原先未用 Lua 时的 worker/channel/额外 Source 租约已经按需化；busy/completions 等其他资源仍存在，新增 inline startup/affinity 状态有常驻大小代价。首次启动线程/channel/调度恢复的总成本仍须完整纳入 cold constructor-through-first 测量，不把成本后移当作收益。Linux 固定 CPU 环境实际 bind/worker mask `[0,1,2,3]`、reactor `[0]`；非 Linux、外部动态 cpuset 轨迹未在本轮执行验证。

## 不利历史和正常构建范围

R1 `48972266146` 的共同测试编译错误 E0597/E0505（0 tests）完整保留。R2 `48974671600` 的真实 parent 14 pass + cold 预期反证 + 既有 GET 观察顺序问题的实际 left2/right1 失败完整保留，candidate 未执行。R3 只移动原有 GET alive→yes 到 active==1 断言之前，建立同 reactor 完成析构后的观察顺序，没有新命令、重试、睡眠或放宽数值。7 个 core helper 文件与 c95 逐字相同。

正常 O3 helper **0887478c / run 48974754419** 仍绑定 **R2 1895234192 / bdb9d5dae3**。每臂 R2→R3 只测试文件和 source manifest 两路径变化；生产/Cargo 输入不变的源码联系已核对，但这不把 R2 normal build 改称 R3 同 tree。其实际大归档尚未本地摄取，未开始本候选正常 O3 性能实验。

## 复核入口

- `independent-pair-audit.json`：完整 joined 结论、4 ELF identities、7 core 文件相等证据。
- `parent/independent-raw-audit.json`、`candidate/independent-raw-audit.json`：实际 rustc/feature/producer、16 项逐一原始目标与 marker。
- 两臂 `raw-ingest-receipt.json`：所有 ZIP/tar 成员和完整 ELF 正文 SHA；原始 ZIP 保留。
- 两臂 `raw/private/`：所有原始 stdout/stderr 与 owned 收尾证据；未筛除负结果。
- `audit_arm.py` / `audit-reuse.diff`：基于已用 R2 原始审计的最小身份与成功结构适配。
- `audit_pair.py`：独立绑定两臂、原始 pair、API run/jobs/artifact、实际 Git 源码及 R2/R3 差异。

下载 request 文件仅为本地私有 0600，不纳入可分享索引；其中临时 URL 不输出。全部本机处理固定 CPU8，独占 I/O 窗口已关闭，后续未重读 ZIP/ELF。
