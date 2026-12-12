# R6 status layout 实际正确性证据

Run **48999509005** 已按冻结 `68bc13e0…` reader 完整摄取并独立复核：**32 次实际执行 = 31 pass + 1 精确冷态资源 negative**；两份 no-Lua build；四份实际 ELF 完整正文；48 个 CI owned stages 中 47 个正常 exit 0、一个指定 target exit 101。六个本地下载/审计阶段全 exit 0、waited、quiescent；本机 0 产品、0 Rust 编译、0 裸 ELF 物化。

## 对照及证据范围

helper `3228d8422e4ba164ca44c3ceffb24c318f79c81f` / tree `950e7dc4e5a6b4c29eda2bfbe8f21e6351b7498f`，唯一 parent `cdef32b5168ad7de707fadf7ee0e86cdd201ea4e`。

- eager common `175751ac1d7b483034d0e85680ad055016c2aa9e` / tree `c505a99d95e717c3ced44ff7f7ba480222be7eb7`，唯一 parent c721。
- R6 candidate `7c929fa5a1e5219389161d34cab169e09ecd994e` / tree `b5dcdedf2102b9a93af855dd94167ab232096e6a`，唯一 parent **2293ae00d21419a96eda023257a7f0f38e964f8b**，并非 c721 的直接子提交。

R6 相对 2293 仅 work.rs、client/pause.rs 与完整 manifest 改动。三个共同测试模块保持同一正文。source before/after、2732 条 manifest、Cargo.lock、完整实际 feature/producer 闭包相等性均核对；没有把编译环境或功能集合关闭后的产物替换成默认完整能力。

本地缺失的 helper/candidate 原始 commit header 使用主控批准的两个完整官方 /git/commits 响应；`raw_header_available=false`、`raw_header_sha256=null` 明确保留。它们的 tree 与 blob 正文使用现有真实本地 Git object 校验，包含 mode/path/Git SHA1/SHA256/长度；不伪造 raw commit。已有 common 原始 commit 仍按原 Git 方式检查。

## 实际门禁

| 臂 | pass | 冷态指定 negative | no-Lua build | CI owned stages | 实际布局 Executor / Waiters / Runtime |
| --- | ---: | ---: | ---: | ---: | --- |
| eager common | 15 | 1 | 1 | 24（23×0，1×101） | 32 / 1256 / 16 B |
| R6 candidate | 16 | 0 | 1 | 24（全 0） | 32 / 1256 / 152 B |

冷态对照只接受 work_lifecycle_tests.rs:667:5 的确切断言、正确线程、left=(1, 1, 2, true)、right=(0, 0, 1, false)，不是 watchdog 或宽泛 panic 短语。候选原 worker panic 的真实位置为 work.rs:356:41，对照为 145:41，thread/message/column 也精确匹配；其余已有允许的 Source fixture panic 按冻结位置核对，没有把额外 panic 隐藏为成功。

每臂默认 libtest 的真实 inventory 为 261 项，选择 16 项，每次运行且只运行 exact 一个 target；其原始输出、计数、终态 marker、编译来源及实际执行 ELF 逐项对应。健康任务在下一次 recv 前已释放 Task/Delivery/Waiters 尾部，外部 drop 后计数归零并自然退出；既有 first handoff、关闭、配置/affinity、同步嵌入式路由与 worker 边界门保持原合同。

实际 Rust 1.100.0 / commit `0ef1bc386059596dada8fb65b50425aab2ea637a`。这是 **O0 correctness**：CGU256、LTO off、debug assertions/overflow checks 开启、完整 default features；所有本地 Cargo producer fresh=false，实际 rustc 命令与 Cargo producer/feature/ELF 关联。no-Lua 编译保留其它八项 server 能力，只构建 lib/bin，不执行该配置。以上不等于正常 O3 性能证据。

## 四个完整 ELF

两原始 raw ZIP 的所有 53 个 tar 成员/臂、所有 ZIP CRC、tar SHA、内层 gzip 和 ELF 正文均流式读到 EOF；独立 summary ZIP 与 raw 内 summary 逐字相等。完整 ZIP 保留，没有复制 tar 或解出裸 ELF。

| 臂 | 归档路径 | 正文 bytes | 正文 SHA256 |
| --- | --- | ---: | --- |
| candidate | private/elf-bodies/full-default-server-lib-test.elf.gz | 202,691,824 | `cb544f4b93e0b94e70522def6b7ddecadf3f4d36ca519a2629cec89c5a01c51b` |
| candidate | private/elf-bodies/without-lua-server-bin.elf.gz | 180,711,624 | `4c91672a5d027e4a57e17a5d51a5f50db9952a3aaaa4918c81e4e96e1fce4748` |
| parent | private/elf-bodies/full-default-server-lib-test.elf.gz | 202,646,808 | `3842db0a1066ac77397773be334f0db4c48fcd1063365cf9b7f06e098eb60bd9` |
| parent | private/elf-bodies/without-lua-server-bin.elf.gz | 180,705,840 | `1732acbc5d76bea864e58b1885535459c301130ea80571ef31e1e2ce2e66bd39` |

四正文合计 **766,756,096 B**。这些 SHA 来自本轮实际全文流式读取，未借用旧 R5 的正常产物或 gate ELF。

## 本机关闭与不利结果

五 ZIP 合计 114,175,572 B。原 128 MiB reserve 与 265,170,516 B 起始预算未降低；结束时可用空间 849,678,336 B。长会话 21398 / 3646 已 collected exit 0，其余四阶段命令实际 completed 0；六个 owned groups 全部 waited/quiescent，三个 0600 私有下载请求已删除。独立 pair 审计正文 SHA256 `49720afe9320f83f4b2a38887d07568ee388e02e2503d5485c64d54f1f0dcbdd`。

首次起始检查因 exec-server transport disconnected 未能创建进程；此基础设施失败已保存在 pre-exec-transport-failure-r1.json，实际 exit 为 null、0 phase。环境恢复后主控明确批准执行原先尚未开始的检查和六阶段，没有自动重跑已经执行的产品或归档阶段。

原 R1 编译失败（0 tests）、R2 观察顺序失败、R3 pair 文件名准备错误、R5 144 格普通 TCP KV 吞吐回退都继续保留。本轮没有调用此前停止的异常复现路线。

R6 的 O0 实际布局支持“Executor/Waiters 恢复至 eager 对照尺寸”这一窄结论；Runtime 仍为 152 B。它不能证明此前 -9.47%/-10.81% 的普通 TCP KV 回退已经消除，也不能抵消旧负项。**R6 仍未采纳性能改动。** 下一步在 eager175751 与7c929 上按原完整默认 O3、CGU1、ThinLTO、debug1、server+五 drivers/10 stages 构建，随后保留原 144 格 driver/runner/冷热阶段与资格门槛复验。
