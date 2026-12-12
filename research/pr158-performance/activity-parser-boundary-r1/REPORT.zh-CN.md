# Activity retention 真实反证：独立原始审计

**结论：历史 retention 的新边界反例已经由实际 libtest 证明；不能采用该生产改动。共同 regression oracle 可独立纳入 PR。** 这不是因 watchdog 超时判红，也没有把 CI 的 success 状态直接等同于测试通过。

实际运行 [48950493631](https://github.com/nazozero/nazo-state/actions/runs/48950493631)，helper `39d528e928c224a335d042f158f1aca4f6ad4b3e` / tree `d8fa0bedc5d3b5cddbec301f74b0fec301ba1e73`。共同基底为 `c776ac89d4a645539c3fa47358a83733aeb9d73c`。原始两 ZIP、完整压缩 ELF、原始 stdout/stderr、源码与失败全保留。

## 实际结果

| 源叶 | 共同旧 oracle | 新 parser-boundary oracle | 实际目标失败 |
|---|---:|---:|---:|
| common `4d7e8698c117b78446fc056df0b53f5406e71756` | 7 通过 | 2 通过 | 0 |
| retention `89116c0de9fa2d7eaa199a72186ec73aa3b4c7f8` | 7 通过 | 0 通过 | 2 |

合计 **16 次通过 + 2 次精确失败**，不是把预期失败改写成零退出。两个失败均保留实际 exit 101，以及通用 owner 的 complete=false；外层只在精确 oracle 和完整回收都成立后接受这一负控。

两个新测试分别为：

- `turn_admission_tests::turn_pause_published_between_commands_finishes_before_next_frame_parse`
- `turn_admission_tests::turn_pause_starting_at_next_frame_parse_does_not_await_the_previous_command`

每个测试均实际完成 ALL/WRITE × 完整命令/48 KiB 未闭合 inline 帧四个子例。common 的八个子例全部为 Acknowledged；retention 的八个子例全部为 WaitingForPreviousActivity。每个子例都先完成真实 PAUSE +OK、旧值断言、UNPAUSE、后续 +OK、最终值断言、控制线程 join 和 Peer 作用域析构，再输出记录。两个测试在全部四例完成后，才于 `turn_admission_tests.rs:607` 的同一目标 assert 失败：

```
PAUSE still awaited previous Activity at next-frame parse
left:  [WaitingForPreviousActivity, WaitingForPreviousActivity,
        WaitingForPreviousActivity, WaitingForPreviousActivity]
right: [Acknowledged, Acknowledged, Acknowledged, Acknowledged]
```

两个负控各只有一个目标 panic，实际 libtest 报告时长分别为 0.01s 和 0.00s。所有 stage 均无 timeout、signal 或 interruption。这些时长仅能排除本次以 10 秒 watchdog 超时充当负控的可能，不能作为产品 PAUSE 延迟或 P99 测量。

## 反证说明

历史候选在上一条命令结束后保留 Activity；下一轮 `pending_activity.take()` 仅移动它，未使 executing 退出。在下一帧 parser gate 已进入之后，真实控制线程的 await_activities 分支再次读取 executing，八个 retention 子例都仍观察到前一命令的执行标志。

第二条新 oracle 特意让 transition 在进入 parser 边界后才发布，因此“解析前检查一次 transition”不能满足这个合同。两种发布顺序均由真实等待分支事件解除测试 gate，随后走真实 admission/PAUSE/UNPAUSE 和最终状态；不存在按无响应、sleep 或 timeout 推断阻塞的步骤。

旧七条测试在两臂均通过，包含每条命令的 PAUSE ALL/WRITE 重检、同连接 exclusive/EXEC 顺序、MONITOR 激活、部分帧释放、UNPAUSE 的控制者等待、Lua Pending/Running/BUSY 和 finishing-shutdown 边界。这说明旧七项绿灯不足以发现保留 Activity 跨过解析工作的公平性问题。

## 编译、源码和所有权证据

独立审计程序没有导入 runner 的结果检查函数。它重新解析 raw Cargo JSON、实际 rustc 命令、全部 test-list/结果/summary、源 diff 和每个 owner 回执。

| 项目 | common | retention |
|---|---:|---:|
| 实际 Cargo artifact 数 | 162 | 162 |
| 实际 fresh first-party artifact 数 | 13 | 13 |
| 已逐项核验的 owned stages | 25 | 27 |
| libtest ELF 正文 bytes | 202,051,968 | 202,071,216 |

两臂全部 Cargo artifact 的 fresh 都为 false。实际 Rust 为 1.100.0、commit `0ef1bc386059596dada8fb65b50425aab2ea637a`、LLVM 23.1.5，host 为 x86_64-unknown-linux-gnu。实际 O0/CGU256/debug0/LTO off、完整 features、依赖和 checked semantic profile 等价；两个真正重编的 ELF 正文不同。

- common ELF SHA256：`b31ef3a8edbede91acc8e6ef38398a17374ca3ff989bd34c1fce4308328d6472`
- retention ELF SHA256：`a04fcbb658abd8285557e57e40bb2634ad39afbbee045999b4e70a62b0f29d26`

累计完整流读 ELF 正文 **404,123,184 B**，未物化裸 ELF，也未执行下载后的 ELF。两 ZIP 的完整 SHA256、三个 member 的 CRC、内层 tar digest、118 个 tar 文件正文与 inventory 全部匹配。原 ZIP 保留作为完整 ELF 压缩证据。

源审计从实际 `materialized-source.diff` 重建三个 Rust 文件，与归档的实际正文、冻结 SHA/Git blob 和完整私有 tree 一致；编译前后 source 状态一致。helper 的实际 GitHub immutable commit 响应绑定到完整树，再对树内各正文核对本地 Git 对象。所有 52 个 stage 均完成 waited/quiescent 核验；其中 50 次退出 0、2 次退出 101，没有历史 PID 的现场重新探测或仅凭 outer complete 推断回收。

编译并非无警告。每臂 stderr 有 1,021 条 warning 标题/汇总行，其中 26 个依赖包的汇总报告合计 995 条 warning；两臂标题多重集一致。全部正文保留，单独见 compiler-warning-summary.json。

## 可独立落 PR 的共同 oracle

`common-oracles-for-pr.patch` 为 **11,326 B**，SHA256：

`1d28408353ffe8308b900c254767482bf852604c3e32813bdd9b27d02c506847`

它只修改 lib.rs、client/pause.rs、turn_admission_tests.rs 三个文件；两个执行点都受 `#[cfg(test)]` 保护，不带入历史 retention 生产改动。现有七条测试和 Peer/helper 正文保持不变。完整逐文件身份见 pr-oracles-source-pins.json。

该 patch 的实际已测基底为 c776，完整共同树为 `4d7e8698c117b78446fc056df0b53f5406e71756`。如果提交时 PR head 已推进，需要接合当前版本并执行相应门禁，不能把这里的 c776 结果改称新头结果。source-manifest 由主控提交时统一刷新。本次未更改 PR ref，也没有合并。

## 证据范围

本轮是完整 feature 构建下 O0 的选定执行/解析边界反证。Peer 的回复走真实 loopback socket，输入直接排入 Connection.rx 后运行 step_with_session；没有把它冒充完整 reactor/network-input 实验。回复、最终值和析构由冻结的真实 Rust assert/作用域验证，未归档 raw packet 或独立 destructor trace。runtime 私有 Git stdout 没有单独保存，但实际三个源码正文和完整 raw diff 已独立重建核对。没有独立 Cargo -Vv，保留并核对了实际 Rust -Vv 和 cargo +1.100.0 命令。

因此可以据此拒绝跨 parser 保留 Activity 的这一实现，并保留共同回归 oracle；不能推导任何正常 O3 吞吐、CPU、内存或 P99 改善。下一种原子协议或其他优化仍需独立证明和实验。

## 重现及最小归档

实际 helper 与全部原始编译、测试、目标失败和 ELF 由 [运行 48950493631](https://github.com/nazozero/nazo-state/actions/runs/48950493631) 的两份 artifact 提供。完整 helper 固定于 [39d528e](https://github.com/nazozero/nazo-state/tree/39d528e928c224a335d042f158f1aca4f6ad4b3e/tools/research/pr158_activity_parser_boundary_r1)，其 plan 绑定两个实际材料化源树和九个测试名称。

本次提交只保留共同回归测试、本说明和已测源码身份；完整工作底稿与原始 ZIP 未重复放入 Git。实际本地独立审计执行顺序为 download.py → ingest.py → audit.py，三者退出码均为0；审计原件 SHA256 为 `8d3e6dc8055fa3e1042a53e897e141c5d8ff3bf3647dd5f870c37c74bf455c2c`。上文所述16次通过和2次目标失败来自冻结 c776 两叶，不能改称其他生产改动的验证结果。
