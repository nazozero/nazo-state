> 发布附记：下文保留冻结前源审记录。Root 随后已发布 R3 common 175751ac1d7b483034d0e85680ad055016c2aa9e 与 candidate 2293ae00d21419a96eda023257a7f0f38e964f8b；实际身份见 root-source-publication.json。尚无 R3 实际产品执行结果，R2 normal 身份保持不变。

# Lazy worker R5：r2 实际失败与最小 oracle r3 修订

## 结论与范围

本次只把既有 `GET alive` → `yes` 的一次往返移到 `clients.active == 1` 断言之前。两个断言原样保留；没有增加或删除网络命令，没有增加重试、等待计数或睡眠，没有改变生产代码、门禁 parser、feature、profile 或预算。整个测试文件字节数与行数不变，原 cold resource 反证仍在 667:5。将该移动逆转后，完整文件与 r2 原文逐字节相同。

这里修复的是观察时点。r2 的额外失败不会被改记为通过，也不据此宣称候选已经通过测试。新的两臂仍须实际执行。

## 实际原始证据

固定 helper `c95eb403f567b41a22dbb08bda4cd14c370508ee` 的 run `48974671600`，parent job `150633185944` 实际使用 common `1895234192c9c365ee24592ab5c4abb695d670c7`，tree `13bd3d38919b2d79c054f7206408d6f0e18f0355`。候选未执行。

实际 stderr 包含：

```text
thread 'nazo-lua' (9056) panicked at crates/nazo-state-server/src/script/work_lifecycle_tests.rs:227:21:
test-only Source prelude failure after accepted first Task

thread 'script::work::lifecycle_tests::real_first_handoff_source_panic_retires_the_socket_and_keeps_terminal_sender_disconnected' (9055) panicked at crates/nazo-state-server/src/script/work_lifecycle_tests.rs:563:5:
assertion `left == right` failed
  left: 2
 right: 1
```

完整 raw 保存于 `../lua-worker-lazy-r5-gate-r2-kit/actual-r2/`。ZIP `16617525283.zip` 为 57,025,595 B，SHA256 `133d8ee166b2aa14c9d942e634bfcb0b9db3ad6839314ad4226943fd338613ea`。流式读取全部 ZIP CRC、tar 成员与两个 gzip ELF 正文，摄取进程 actual exit 0；不解出 ELF，不执行产品。摄取成功不等于产品门禁成功。

- full-default libtest ELF：202,646,808 B，SHA256 `3bc3a19c3ae83a4b7842218b531bba06e90d7d392e9a5156740c8920ebb9a1b6`。
- no-Lua server ELF：180,705,840 B，SHA256 `1732acbc5d76bea864e58b1885535459c301130ea80571ef31e1e2ce2e66bd39`。

`raw-ingest-receipt.json` 和 `ingest-r1-execution.json` 保留完整摄取身份和退出状态。额外失败原 stderr 保存于 `raw/private/real_first_handoff_source_panic_retires_the_socket_and_keeps_terminal_sender_disconnected/runner.stderr.log`。

## 原前置为何不足

以下依据上述 common 的精确 Git 源码；candidate 的相关 completion 和 Permit 生产逻辑没有改变。

1. `reactor.rs:88–110` 在每 turn 开头取走 Finished。`let peer = finished.connection` 将 Connection 移到更内层局部变量；错误结果走 `continue`。
2. 退出这一迭代时，局部 `peer` 先析构，随后部分移动的 `finished` 的剩余字段（包括 `permit`）析构。`lib.rs:83–102` 的 Connection 先声明 socket，再是输入/输出与 Session 等字段。socket EOF 因而可先于 Permit 的析构被对端观察到。
3. `admission.rs` 的 `Permit::drop` 才执行 `active.fetch_sub(1, Relaxed)`。worker 的 `probe.exited` 与 Source Arc 退休发生在另一个执行所有者上，不能证明 reactor 已经执行该 Drop。
4. r2 在 EOF、worker 退出、Source Arc 回到 1、busy=false 后直接读取 active。因此 left=2/right=1 与这条合法释放间隙相符。仅凭本次 raw 不能把中间观察值称为持久泄漏；更不能据此放宽计数到 2。

## 修订后的先后关系

`ordinary` 与 `failed` 都通过同一个 `Reactor::start` 实例的 `admit` 进入同一线程；本测试没有第二个 reactor。已有 `GET alive` 的请求在确认 failed socket EOF 后才写入，它不是事先排队的响应。

同一个 reactor 必须先退出当前错误 completion 的迭代，完成 Connection 与剩余 Finished/Permit 的销毁，才会进入后续事件与 `step_with_session` 处理这条新 GET。`request` 要完整读到 `$3\r\nyes\r\n` 才返回。此时再读取 active，检查的是该 reactor 已经过释放边界后的状态。仍严格要求 active=1，并继续要求 view 已退出一次。

因此新观察关系是：

`failed socket EOF` → `客户端发送原有 GET` → `同一 reactor 完成 Finished/Permit Drop` → `同一 reactor 执行 GET 并返回完整回复` → `active == 1`。

它没有用等待 active 达标来定义成功。若 Permit 真正未退休，GET 成功后计数仍为 2，原值断言仍失败。若 reactor 无法继续服务，原读超时仍是失败。原有第二次向已断开的 sender 交接后，测试已经先做同一 ordinary socket 的 PING 往返再读 active，因此该段保持原文。

## 固定身份与正常构建边界

- r2 共同 oracle：33,640 B，SHA256 `8f514f9e4a0270d2598cc342453754960321ec569f74fe59bd1dd1667a3cc91e`，Git blob `d8bd09827b090d8c0c91fde243bd338975b38fed`。
- r3 共同 oracle：33,640 B，SHA256 `c0f9f7c6bedd63208b17c9f40446f4024d5344df2003d32919303a366eb156ab`，Git blob `fcad8ee96cd001b00a1c7f99c1b97b8c2fdf035a`。
- `oracle-only.patch`：636 B，SHA256 `de73e2eab626984028e46b603cb3dceb9f5f6a90d6ac42a015b4d47847efea59`。

`before/`、`after/` 保存完整前后文件，`source-review.json` 保存上述身份和逆变换证明。尚未发布 r3 源身份、运行新的门禁或改 ref。

正在执行的 normal 构建保持实际 r2 pair `189523...` / `bdb9...` 及其 tree；绝不将其标为 r3 同树产物。后续可通过明确的仅 cfg(test) oracle 差异与生产/Cargo/normal recipe 原字节核验关联两者，但最终仍分别报告其真实源身份。
