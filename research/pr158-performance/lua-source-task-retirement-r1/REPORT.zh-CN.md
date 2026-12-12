# Lua 工作线程：归还数据源初始化失败前已接收的任务

本改动修复一个已由真实执行复现的生命周期缺陷。工作线程已接收 Lua Task、数据源尚未把引擎视图交给回调时，如果 `EngineSource::with_engine` 退出，原实现会丢弃 Task，却留下 `busy=true`，也不会发布完成项或唤醒等待者。

修复把首个已接收 Task 保留在数据源回调之外。数据源未进入回调时，回调拥有的 Receiver 先析构；随后工作线程归还失败的完成项、释放 claim 并唤醒等待者，最后继续原 panic。已有执行中 panic 的“断开 Receiver → 释放 claim → 唤醒 → unwind”顺序保持不变，避免另一个反应器把任务送进即将消失的接收端。完成项继续持有连接和 admission permit，直到原完成消费路径接手；没有提前归还许可或制造第二个完成项。

## 实际对照与反证

实际运行：[48955395430](https://github.com/nazozero/nazo-state/actions/runs/48955395430)。共同叶 `ef1e8fa68bf3e56fdecfd1a198fc386c1cfa3c1a` 和修复叶 `541d2d692ca72e9919c1f795415cedc58f668ec0` 的唯一父提交都是 `c776ac89d4a645539c3fa47358a83733aeb9d73c`。两臂执行同一新增 oracle 和原有三个 worker 测试；共 **7 项正例通过、1 项原实现的精确目标失败**，不是八项通过。

新增 oracle 先通过真实 `claim`/`dispatch` 接收 Task，再让受控 Source 在调用视图回调前 panic。它等待 Source 最后一个 worker owner 消失和回调实际析构，然后读取终态。三秒 watchdog 仅限制基础设施退出等待，不能替代缺陷断言。

| Source producer 已退出后的终态 | 原实现 | 修复 |
| --- | ---: | ---: |
| 已发布 Finished 数 | 0 | 1 |
| busy | true | false |
| 仍由失败完成项持有的 active permit | 0 | 1 |
| 就绪槽位 | 空 | 2、19 |
| Source / Waiters owner 数 | 1 / 1 | 1 / 1 |

原实现是在精确测试线程的 `work_tests.rs:395:5` 失败，消息为 `accepted Task retirement after Source producer exited`，左右值为 `(0, true, 0)` 和 `(1, false, 1)`，exit 101、耗时 0.02 秒。修复后同一测试通过：消费并丢弃失败完成项后 active 降为 0，socket 对端收到 EOF，后续向断开的 worker 投递会返回错误、释放 claim/permit，且不会伪造完成项。原有三项继续验证执行中 panic 的断开顺序、投递失败的许可和唤醒回收，以及反应器连接存活。

## 构建与独立复核

两臂均是新建 target 的真实 full-default server libtest，Rust 1.100.0，O0、debug0、256 codegen units，启用 debug assertions 和 overflow checks。服务实际启用全部九项能力：Lua、JSON、Search、Vector、TimeSeries、Probabilistic、Replication、Cluster、Sentinel。实际 Cargo artifacts 全为 `fresh=false`；原始 core/server rustc 参数与 Cargo feature 集一致。

独立读取器重新读取原始 stdout/stderr、22 个 owned 子命令的退出与回收、完整 Git source manifest、helper blobs、Cargo.lock 和两臂实际 compiler artifacts。21 个子命令 exit 0，另一个为上述精确 oracle 的 101；所有子进程组 waited/quiescent，无超时、信号或中断。五个 ZIP 的 API 长度/SHA256 与全部 CRC 经核验，两个不同 ELF 的完整正文流式校验；没有用生产者的汇总解析器替代独立判定。具体身份、正文哈希和观测记录见本目录 `source-pins.json`。

本地读取器准备阶段发生过两次断言/解析错误：Cargo.lock 与汇总的版本排序不同，以及无关依赖的多行环境变量不能按单行解析。这些失败源与说明保留；修正只影响读取器，未改变 CI 输出、产品、断言或测试合同。最终独立读取退出 0。

## 集成与成本边界

PR 集成父提交为 `3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a`，两个产品/测试文件与实际修复叶逐字相同；此前 Activity 解析边界回归测试完整保留。上述成对实验的基底仍是 c776，不能称为已经对新的组合提交重新构建。组合提交继续接受 PR 的完整 CI。

线程和 channel 仍在原安装时点创建。本修复把 Source 视图初始化延至首个已接收 Task，因此可能改变首次脚本的初始化时点；不据此宣称冷启动、吞吐、P99 或闲置线程成本改善。独立的 lazy worker 和 Lua 效率研究另行验证。

全局性能任务仍未完成。3cc 的一次完整能力 CI 还曾在 `sync/Resp2 open` 阶段触发五秒进度 watchdog，同一 head 的另一轮通过；该原始失败单独保留，不能由本次定向 worker 修复的通过结果抵销，也未通过放宽阈值处理。
