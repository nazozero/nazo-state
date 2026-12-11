# Completion study：独立驱动审查

**已指出的两项问题已修订，当前没有发现额外的提交阻断。** 此结论是源码、
Python 控制与冻结合同审阅，不是 Rust 类型编译或产品实测通过。

审阅对象位于 `../completion-study`：`lua_path_bench.rs`、`lua_path_bench/completion.rs`、
`lua_completion_ci.py`、`lua_completion_panel.py`、`lua_completion_analyze.py`、
`completion_protocol.json` 与 `test_lua_completion_study.py`。七个文件的实际
SHA/长度在 `study-review-source-before.json` 与 `study-review-source-after.json`；
本次 Python controls 运行前后完全相同。

## 已修正发现

1. 原 protocol.oracle_scope 借用了不存在的 errors/read-only rejection 覆盖。
   已依据 d5 冻结两 exact 的源码确认这两项不在其中，作者修为普通成功请求、
   函数库及正常关闭/重开，并明确排除错误回复和只读拒绝。冻结产品、试题和
   既有证据没有改写；没有为了文案临时添加新试题。
2. 原 `ordinary_thread.join().map_err(...)?` 会在普通 lane panic 时跳过 Lua
   handle 的 join。作者现先收集两个 join，再传播任一错误。已实际读回修订。
   Barrier 释放前的分配/线程启动失败仍不由 LaneGuard 的 flag4 释放，因此
   文档明确限定为外层 driver 进程失败/timeout 与 owned-server 清理范围，
   没有新增复杂启动状态机或声称内部处理所有 panic。

## 时序、分母及状态核查

- 两 lane 都在相同 Barrier 后发请求；共同 start 在创建两个线程前，包含
  spawn/join 费用。结束要求共享时间至少5秒且双方至少1000 ACK；每 lane 的
  active/start/finish 独立保留。这符合已声明协议，不能把它描述为每 lane
  必定独立执行满5秒或完整相同操作组合。
- 每次普通 GET 校验固定32字节；每次 EVAL 校验 sum=32896 及严格连续计数。
  Lua 脚本始终经公开 EVAL/INCR，未替换为本地循环或减少原子/持久化合同。
  measured counter 从 cold+32 warmup 延续，最终 GET 必须等于1+32+Lua ACK。
- CPU 起止包围创建线程、两个完整 loop 与 join；server process 与整个
  two-thread driver process 分列，分母是两 lane 所有 measured ACK 之和。
  没有将某一 process CPU 划给单独 lane；不同候选的完成操作配比可能变化，
  总 CPU/op 不可单独归因为 Lua CPU/op。两个 lane 吞吐/P99仍分开保留。
- 先 join 两 lane，再采 CPU/内存、核最终值、公开 QUIT+drop、采关闭内存，
  最后排序/构建直方图。结果没有把排序费用计进测量 CPU，完整原 latency
  samples 的容量保留在 driver memory 观察中，不能称为产品内存。
- `Tcp` 与 `Options` 全部拥有其线程所需数据，未见跨线程借用失效；两个
  socket 分别归一 lane。INFO SERVER 核 PID，两次 HELLO3 核 protocol=3；
  Lua数组整数与GET bulk可由既有 RESP2 frame helper 等价解码。
- 成功关闭后，Write/Sync 用原数据目录重开，原始 RESP 值必须匹配普通固定
  字节和 Lua 最后 ACK。`owned_server` 要求 SHUTDOWN NOW 空EOF、exit0，
  timeout/early exit/terminate不会被记为正常关闭。失败文件留存，未产生
  complete.json 的面板不能被 analyzer 接受。
- 冻结30主格+6扰动格，六平衡对；所有432个主/扰动AA观察完成并过门后才
  进入AB。启动另有72个观察/面板，只给配对描述，不声称启动P99或同样的
  吞吐AA门。P99样本低于10000明确标描述性，不升级为改善结论。

## 实际轻量验证

只运行了一次：

```sh
PYTHONDONTWRITEBYTECODE=1 python -m unittest discover -s tools/redis_compat -p test_lua_completion_study.py -v
```

实际 **17 tests / 0 failures / 0 errors，0.004s**。原输出保存在
`study-controls.stdout`、`study-controls.stderr`。控制覆盖协议弱化、缺尾样本、
量化值、CPU分母、丢ACK终态、关闭失败、缺phase、源码替换、持久化原响应及
不利配对保留；这不是数据库/线程/原生网络的实际测试。

源码和 frozen source proof 被审查，真实 Rust 编译/链接、同O3公开exact与
完整生命周期AA/AB仍需隔离 runner 实际执行。没有因本次轻量通过降低这些门。
