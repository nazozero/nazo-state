# D：真实 completion owner 的确定性批量门（源码完成，待远端验收）

冻结目标为 `d5d228eece661e71526b4154a62ac390d3458260`。这是针对该候选真实局部计数的补充内部正确性门，不改 `e87a0011 → d5d228ee` 性能对照的源 SHA，不把内部观察计数反推为公共 API 的性能性质。

## 可行性与最小范围

可以使用现有 `reactor::run(Source::Assigned)`、真实 `Executor::install`、两个真实 TCP Connection 和 `Memory`，不需要替代 Engine 或计数模型，不改变 release 的数据结构、分支、原子或分配。所有新增观察/停顿点及私有 fixture 均由 `#[cfg(test)]` 包围。两个生产源文件合计新增 48 行 test-only 声明/调用；新增私有测试文件包含真实 fixture、取消/超时清理及事件断言，约 540 行。另有独立 exact CI 工具、证据解析控制与 source-manifest 定点更新。

需要观察的是实际 `script_pending`、实际 `Completions::take()` 返回批次及实际 peer/free slots。不会生成 Finished、跳过 take、修改 script_pending、伪造 readiness 或以自己的递增/递减模型代替本地状态。

测试只执行两次短 EVAL 和后续 PING/SET/GET/QUIT，不采集性能；成功路径应很短，但每个控制等待仍必须有失败取消与超时。当前已完成源码与轻量控制，G 锁期间未在本机编译、跑产品或跑性能。后续由独立 Actions 编译并精确执行，不能把当前 rustfmt 解析通过称为 Rust 类型编译通过。

## 调度：在第二次真实 claim 之前暂停

`lib.rs` 已在完整请求解析、ACL 与 script barrier 判断后调用 `Executor::claim()`。第一 worker 暂停在 `step_with_session` 之前时，executor claim 已占用，但 `clients.script_active()` 尚为 false，所以第二个完整 EVAL 必然会到达真实 claim。利用此点比“发送请求后要求 poll 一次同时返回两个 readiness”更确定。

1. 两个 TCP peer 准入同一个真实 reactor，并分别完成普通 PING。每个 fixture 使用独立 waiters/worker/私有通道；注册仅使用 test thread-local，不使用全局跨测试开关。
2. 第一 EVAL 由 reactor 正常 claim/dispatch。worker 的 test-only 执行前 gate 暂停它。等待真实 dispatch 后 observer 读到 `script_pending=1`，并等待 worker 已到达执行前 gate；两个事件可以任意先后到达。
3. 发送第二 EVAL。完整解析后的第二次 `Executor::claim` 在 CAS 前进入 test-only gate。此时 owner 已经完成本轮顶部 take，且实际 executor busy 为 true；无需假设同一 poll 返回两个事件，也不需要 peek/克隆 socket 或假 readiness。
4. 释放第一 worker，让它正常执行、push Finished、release busy、wake。worker 在真实发布与 release 后发送私有确认。只有收到确认后，才放行第二个 claim。第二次真实 CAS、dispatch 成功，owner 的现有 `+=1` 使真实局部值变为 2。
5. owner 在该成功 dispatch 后的 test-only gate 暂停。第二 worker 正常执行并发布；确认第二次 push+release 后放行 owner。下一轮真实 take 必须观察 `pending_before=2`、`batch.len=2`，两个 slot 与先前两个真实 dispatch 的 distinct slots 一致。
6. 逐个真实 Finished 消费后观察实际值 `2→1→0`，完整批次后 peers 两个 slot 已归还，free 不含这些 occupied slots 且没有重复。读取两个真实 EVAL 回复；在同样两个连接完成普通 PING 与 SET/GET；QUIT/EOF，确认 Permit active 回落。关闭 Assigned source，join reactor；释放 waiters/channel，确认 worker 生命周期结束。

这里的暂停点只选择合法的线程抢占时刻。尤其第一 worker 的完成发布位于 owner 本轮 take 和第二次成功 dispatch 之间，因此第一 completion 必须仍在原队列；`pending=2` 和 `batch=2` 不依赖随机调度碰巧出现。

## 钩子形状与失败清理

`work.rs`：test-only active fixture 捕获、`Executor::claim` CAS 前观察、worker 执行前 gate、push+release 后确认。生产 struct 不增字段。`reactor.rs`：test-only fixture 捕获、take 后（读取实际 count/批次）、现有 decrement 后、完整 drain 后（真实 occupied/free）、成功 dispatch 现有 increment 后。两个线程使用同一 fixture 的不同控制端；通道关闭须能解开全部 gate。

测试 RAII teardown 先取消所有 gate，再关闭 Assigned sender/wake，再等待 reactor；随后释放 waiters，让真实 receiver 退出，并验证 worker exit 信号。每个事件的等待有界，整个 Actions exact 另有进程超时。超时即失败，不重测直到碰到想要的批次。不得在 worker 持有队列锁、client admission 锁时等待测试 gate；所有 proposed gates 均在这些锁外。

新增测试名：`script::work::owner_tests::pending_count_drains_two_real_completions_after_owner_gap`。只在测试构建中暴露 `owner_tests` 模块以跨 sibling 调用，不扩大产品公共 API。测试文件按最终布局确定 exact 名称，并通过实际 test list 校验。

## 分期与验收边界

最小首期只实现上面的真实批量门。可复用同一 fixture 再补的独立情形：dispatch 成功返回与 increment 之间 worker 已发布的合法瞬态；真实 worker panic 后唯一 Err Finished 的 1→0；既有 dispatch rejection 用例增加真实 count=0 观察。后两项先保持为后续边界，不能用首期 batch 成功代称异常路径已经运行。

源码门：rustfmt、精确 product diff 审查、source manifest 的定点更新，确认非 test 构建没有探针字段或调用。远端门：固定同一完整 product features，实际 test list 和唯一新增 O3 exact；不重复已有 worker panic/rejection exact。完整原始 stdout/stderr、源 SHA/flags、测试 ELF 本体及 12 条真实观察保留在 artifact。是否需要加更广测试由这项门出现的具体风险决定，不运行性能，也不替换正在进行的 completion 研究二进制。

## 当前验证与复现

`docs/convergence/lua-completion-owner-controls` 保存源码边界、24 条 Python 对抗控制、rustfmt 与 CLI/AST 的原始收据。源码边界工具只对两个修改文件中的限定 standalone `cfg(test)` 节点进行结构擦除，再与 d5 对应非 test 源逐行比较（忽略空行）；新增 12 个节点全部擦除后相等。它不是 rustc 的实际宏展开，不能证明新测试 ELF 与原性能 ELF 相同。远端构建与真实 exact 尚未运行。

新 workflow `d-completion-owner-correctness.yml` 只响应本专项分支或手动触发，使用独立 hosted runner 与全新 target。固定 rustc 1.100.0、O3/LTO off/debug 0/CGU 128，默认完整产品能力加显式 sentinel/vector/timeseries/probabilistic；验证实际 Cargo features/profile 和 rustc 参数，不启用研究性 research-uring。编译完成后列出实际 lib-test binary，确认唯一目标名称，再执行一次 `--exact --test-threads=1 --show-output`。这使成功状态下也保留真实事件而不破坏 named-test pass 行。

入口：

```bash
python3 -m unittest discover -s tools/redis_compat/completion_owner_gate -p 'test_*.py' -v
python3 tools/redis_compat/completion_owner_gate/source_boundary.py --repository . --output /tmp/owner-source-boundary.json
# 下一条只在已隔离的 Actions 执行环境运行：
python3 tools/redis_compat/completion_owner_gate/run.py --repository "$GITHUB_WORKSPACE" --output "$RUNNER_TEMP/completion-owner-evidence" --target "$RUNNER_TEMP/completion-owner-target"
```

新 test 源文件的 SHA-256 在 controls receipt 与远端 `sources` 中独立记录。新 `cfg(test)` ELF 明确是新增正确性门的产物；原 `48813408572` 的 e87/d5 性能 pair、源与二进制不变，未取消或重跑。
